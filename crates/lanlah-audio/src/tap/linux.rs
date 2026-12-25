//! Hears what single programs play.
//!
//! The sound server passes on a copy of what a single program plays, if somebody
//! asks for it: `PulseAudio` does, and so does `PipeWire`, which speaks the same
//! language. All programs that matter are added up here.

use std::collections::{HashMap, VecDeque};
use std::ffi::CString;
use std::io::{BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
use std::{fs, io};

use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    self, AuthParams, AuthReply, ChannelMap, ClientInfo, Command, CommandReply,
    CreateRecordStreamReply, MAX_VERSION, Prop, Props, ProtocolError, RecordStreamParams,
    SampleFormat, SampleSpec, SetClientNameReply, SinkInfo, SinkInputInfo, SubscriptionEventType,
    SubscriptionMask, TagStructReader,
};

use super::{Origin, Sample};
use crate::{BLOCK, RATE};

/// Belongs to messages that are not samples.
const CONTROL: u32 = u32::MAX;
/// How long a program that plays something may be late.
const PATIENCE: Duration = Duration::from_millis(60);
/// How long the server may take to answer in the beginning.
const ANSWER: Duration = Duration::from_secs(3);
/// Samples of a program that may wait for others. More would be a delay.
const WAITING: usize = 8 * BLOCK;
/// Larger messages do not exist.
const LARGEST: u32 = 16 << 20;

/// Why the server is of no use any more.
pub(crate) type Error = ProtocolError;
type Result<T> = std::result::Result<T, Error>;

/// What an answer will be about.
#[derive(Clone, Copy)]
enum Question {
    Sinks,
    Clients,
    Programs,
    /// A copy of what a program plays, by its number.
    Copy(u32),
}

/// Something that a program plays.
struct Program {
    /// Its number.
    input: u32,
    /// The speakers it uses.
    sink: u32,
    /// Where its samples arrive.
    channel: Option<u32>,
    waiting: VecDeque<Sample>,
    /// Whether samples have come lately.
    is_playing: bool,
}

/// Hears what programs play.
pub(crate) struct Tap {
    origin: Origin,
    socket: BufReader<UnixStream>,
    version: u16,
    /// Counts what was asked.
    count: u32,
    questions: HashMap<u32, Question>,
    /// Who records what speakers play, by the numbers of the speakers.
    monitors: HashMap<u32, u32>,
    /// The processes behind everybody who is connected.
    clients: HashMap<u32, u32>,
    programs: Vec<Program>,
    /// When the next block has to be passed on, however many samples there are.
    due: Instant,
}

/// Asks something and waits for the answer. Only for the beginning.
fn ask<T: CommandReply>(
    socket: &mut BufReader<UnixStream>,
    number: u32,
    command: &Command,
    version: u16,
) -> Result<T> {
    protocol::write_command_message(socket.get_mut(), number, command, version)?;
    protocol::read_reply_message(socket, version).map(|(_, reply)| reply)
}

/// The process that something belongs to.
fn process(props: &Props) -> Option<u32> {
    let own = props.get(Prop::ApplicationProcessId);
    // PipeWire finds it out by itself where a program does not say it.
    let text = own.or_else(|| props.get_bytes(c"pipewire.sec.pid"))?;
    let text = String::from_utf8_lossy(text);
    text.trim_end_matches('\0').parse().ok()
}

/// Who has started a process.
fn parent(process: u32) -> Option<u32> {
    let about = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    // The name comes before that, and there can be anything in it.
    let (_, rest) = about.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// Whether a process is another one, or was started by it.
fn belongs(process: u32, to: u32) -> bool {
    let line = std::iter::successors(Some(process), |process| parent(*process));
    line.take(32).any(|process| process == to)
}

impl Tap {
    pub(crate) fn open(origin: &Origin) -> Result<Self> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, "there is no sound server");
        let place = pulseaudio::socket_path_from_env().ok_or_else(missing)?;
        let socket = UnixStream::connect(place)?;
        socket.set_read_timeout(Some(ANSWER))?;
        socket.set_write_timeout(Some(ANSWER))?;
        let mut socket = BufReader::with_capacity(1 << 16, socket);
        let cookie = pulseaudio::cookie_path_from_env().and_then(|path| fs::read(path).ok());
        let greeting = Command::Auth(AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie: cookie.unwrap_or_default(),
        });
        let reply: AuthReply = ask(&mut socket, 0, &greeting, MAX_VERSION)?;
        let version = reply.version.min(MAX_VERSION);
        let mut props = Props::new();
        props.set(Prop::ApplicationName, c"LANlah");
        if let Ok(id) = CString::new(std::process::id().to_string()) {
            props.set(Prop::ApplicationProcessId, id);
        }
        let name = Command::SetClientName(props);
        let _: SetClientNameReply = ask(&mut socket, 1, &name, version)?;
        let mut tap = Self {
            origin: origin.clone(),
            socket,
            version,
            count: 1,
            questions: HashMap::new(),
            monitors: HashMap::new(),
            clients: HashMap::new(),
            programs: Vec::new(),
            due: Instant::now(),
        };
        let news = SubscriptionMask::SINK | SubscriptionMask::SINK_INPUT;
        tap.send(&Command::Subscribe(news), None)?;
        tap.send(&Command::GetSinkInfoList, Some(Question::Sinks))?;
        Ok(tap)
    }

    fn send(&mut self, command: &Command, question: Option<Question>) -> Result<()> {
        self.count += 1;
        if let Some(question) = question {
            self.questions.insert(self.count, question);
        }
        let socket = self.socket.get_mut();
        protocol::write_command_message(socket, self.count, command, self.version)?;
        socket.flush()?;
        Ok(())
    }

    /// Asks for everything that is played.
    fn ask_around(&mut self) -> Result<()> {
        self.send(&Command::GetClientInfoList, Some(Question::Clients))?;
        self.send(&Command::GetSinkInputInfoList, Some(Question::Programs))
    }

    /// Whether others should hear something.
    fn matters(&self, input: &SinkInputInfo) -> bool {
        let client = || self.clients.get(&input.client_index?).copied();
        let process = process(&input.props).or_else(client);
        match self.origin {
            Origin::Program(wanted) => process.is_some_and(|process| belongs(process, wanted)),
            _ => process != Some(std::process::id()),
        }
    }

    pub(crate) fn listen(&mut self, hear: &mut dyn FnMut(&[Sample])) -> Result<()> {
        loop {
            let playing = self.programs.iter().filter(|program| program.is_playing);
            let is_complete = playing.clone().all(|p| p.waiting.len() >= BLOCK);
            let is_quiet = playing.count() == 0;
            let now = Instant::now();
            if now >= self.due || (is_complete && !is_quiet) {
                hear(&self.mix());
                let is_quiet = self.programs.iter().all(|program| !program.is_playing);
                self.due = if is_quiet {
                    // Time goes on without any sound. After a long sleep, there is
                    // no use in catching up.
                    let next = self.due + Duration::from_millis(10);
                    if next + PATIENCE < now { now } else { next }
                } else {
                    now + PATIENCE
                };
                return Ok(());
            }
            if self.has_news(self.due - now)? {
                self.read()?;
            }
        }
    }

    /// Adds up ten milliseconds of everything.
    fn mix(&mut self) -> [Sample; BLOCK] {
        let mut mix = [Sample::default(); BLOCK];
        for program in self.programs.iter_mut().filter(|p| p.is_playing) {
            // Whoever has nothing more to say is not waited for any longer.
            program.is_playing = program.waiting.len() >= BLOCK;
            let count = program.waiting.len().min(BLOCK);
            for (sum, sample) in mix.iter_mut().zip(program.waiting.drain(..count)) {
                sum[0] += sample[0];
                sum[1] += sample[1];
            }
        }
        mix
    }

    /// Waits until the server says something.
    fn has_news(&self, patience: Duration) -> Result<bool> {
        if !self.socket.buffer().is_empty() {
            return Ok(true);
        }
        let mut entry = libc::pollfd {
            fd: self.socket.get_ref().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Rounded up, or it would ask again and again in the last millisecond.
        let patience = patience.as_micros().div_ceil(1000) as libc::c_int;
        // SAFETY: There is exactly one entry, and it outlives the call.
        match unsafe { libc::poll(&raw mut entry, 1, patience) } {
            0 => Ok(false),
            count if count > 0 => Ok(true),
            _ => match io::Error::last_os_error() {
                error if error.kind() == io::ErrorKind::Interrupted => Ok(false),
                error => Err(error.into()),
            },
        }
    }

    /// Takes the next message.
    fn read(&mut self) -> Result<()> {
        let head = protocol::read_descriptor(&mut self.socket)?;
        if head.length > LARGEST {
            return Err(ProtocolError::Invalid("a message is too large".to_owned()));
        }
        let mut data = vec![0; head.length as usize];
        self.socket.read_exact(&mut data)?;
        if head.channel != CONTROL {
            self.take(head.channel, &data);
            return Ok(());
        }
        let mut data = data.as_slice();
        let (number, command) = Command::read_tag_prefixed(&mut data, self.version)?;
        match command {
            Command::Reply => {
                if let Some(question) = self.questions.remove(&number) {
                    self.learn(question, data)?;
                }
            }
            Command::Error(error) => {
                // Programs end at any moment, also while we ask for them.
                if let Some(Question::Copy(input)) = self.questions.remove(&number) {
                    tracing::debug!(%error, "a program cannot be heard");
                    self.programs.retain(|program| program.input != input);
                }
            }
            Command::SubscribeEvent(event) => {
                use protocol::SubscriptionEventFacility::{Sink, SinkInput};

                match (event.event_facility, event.event_type) {
                    (Sink, SubscriptionEventType::New) => {
                        self.send(&Command::GetSinkInfoList, Some(Question::Sinks))?;
                    }
                    (SinkInput, SubscriptionEventType::Removed) => {
                        let is_gone = |program: &Program| Some(program.input) == event.index;
                        self.forget(is_gone)?;
                    }
                    (SinkInput, _) => self.ask_around()?,
                    _ => {}
                }
            }
            Command::RecordStreamKilled(channel) => {
                self.programs
                    .retain(|program| program.channel != Some(channel));
            }
            _ => {}
        }
        Ok(())
    }

    /// Takes samples.
    fn take(&mut self, channel: u32, data: &[u8]) {
        let programs = &mut self.programs;
        let program = programs.iter_mut().find(|p| p.channel == Some(channel));
        let Some(program) = program else {
            return;
        };
        let (values, _) = data.as_chunks::<4>();
        let (samples, _) = values.as_chunks::<2>();
        let samples = samples.iter().map(|sample| sample.map(f32::from_le_bytes));
        program.waiting.extend(samples);
        let late = program.waiting.len().saturating_sub(WAITING);
        program.waiting.drain(..late);
        program.is_playing |= program.waiting.len() >= BLOCK;
    }

    /// Hears the answer to a question.
    fn learn(&mut self, question: Question, mut data: &[u8]) -> Result<()> {
        let mut answer = TagStructReader::new(&mut data, self.version);
        match question {
            Question::Sinks => {
                while answer.has_data_left()? {
                    let sink: SinkInfo = answer.read()?;
                    if let Some(monitor) = sink.monitor_source_index {
                        self.monitors.insert(sink.index, monitor);
                    }
                }
                self.ask_around()?;
            }
            Question::Clients => {
                self.clients.clear();
                while answer.has_data_left()? {
                    let client: ClientInfo = answer.read()?;
                    if let Some(process) = process(&client.props) {
                        self.clients.insert(client.index, process);
                    }
                }
            }
            Question::Programs => {
                let mut inputs: Vec<SinkInputInfo> = Vec::new();
                while answer.has_data_left()? {
                    inputs.push(answer.read()?);
                }
                inputs.retain(|input| self.matters(input));
                // Whoever has moved to other speakers has to be asked for again.
                self.forget(|program| {
                    let mut inputs = inputs.iter();
                    !inputs.any(|i| (i.index, i.sink_index) == (program.input, program.sink))
                })?;
                for input in inputs {
                    if self.programs.iter().all(|p| p.input != input.index) {
                        self.hear(&input)?;
                    }
                }
            }
            Question::Copy(input) => {
                let copy: CreateRecordStreamReply = answer.read()?;
                let program = self.programs.iter_mut().find(|p| p.input == input);
                match program {
                    Some(program) => program.channel = Some(copy.channel),
                    None => self.send(&Command::DeleteRecordStream(copy.channel), None)?,
                }
            }
        }
        Ok(())
    }

    /// Asks for a copy of what a program plays.
    fn hear(&mut self, input: &SinkInputInfo) -> Result<()> {
        let Some(monitor) = self.monitors.get(&input.sink_index) else {
            return Ok(());
        };
        let block = (BLOCK * size_of::<Sample>()) as u32;
        let wish = Command::CreateRecordStream(RecordStreamParams {
            sample_spec: SampleSpec {
                format: SampleFormat::Float32Le,
                channels: 2,
                sample_rate: RATE,
            },
            channel_map: ChannelMap::stereo(),
            source_index: Some(*monitor),
            buffer_attr: BufferAttr {
                max_length: u32::MAX,
                fragment_size: block,
                ..BufferAttr::default()
            },
            flags: StreamFlags {
                // Nothing may move it to a microphone.
                no_move: true,
                adjust_latency: true,
                ..StreamFlags::default()
            },
            direct_on_input_index: Some(input.index),
            ..RecordStreamParams::default()
        });
        self.programs.push(Program {
            input: input.index,
            sink: input.sink_index,
            channel: None,
            waiting: VecDeque::new(),
            is_playing: false,
        });
        self.send(&wish, Some(Question::Copy(input.index)))
    }

    /// Does not listen to some programs any more.
    fn forget(&mut self, is_gone: impl Fn(&Program) -> bool) -> Result<()> {
        let gone: Vec<_> = self.programs.extract_if(.., |p| is_gone(p)).collect();
        for channel in gone.iter().filter_map(|program| program.channel) {
            self.send(&Command::DeleteRecordStream(channel), None)?;
        }
        Ok(())
    }
}
