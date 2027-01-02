//! A rule that somebody has proposed, and what everybody thinks of it.

use iced::widget::{Column, Space, container};
use iced::{Shrink, Top};
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::Timestamp;
use lanlah_engine::{Content, Outcome, Proposal, Vote};

use super::connections::fact;
use super::{INDENT, letter_of, origin};
use crate::app::chat::Post;
use crate::app::{App, Menu, Message, keeping};
use crate::ui::ballot::{Ballot, LETTER, Stand};
use crate::ui::controls::{SMALL, Side, icon_button, tip, verdict};
use crate::ui::floating::Place;
use crate::ui::fold::named;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::switchboard::EDGE;
use crate::ui::theme::{DISPLAY, NAME, size};
use crate::ui::{Element, icons};

/// Longest line for a vote.
const MEASURE: f32 = 560.0;
/// Width of the menu with everybody who has voted.
const WIDTH: f32 = 468.0;

pub(super) fn view<'a>(app: &'a App, post: &Post, proposal: &Proposal) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let outcome = outcome(proposal, ui.time.now());
    let is_open = outcome == Outcome::Open;
    let place = post.entry.conversation;
    let author = app.name_in(place, proposal.author);
    let who = keeping::proposer(ui.lang, proposal, app.me, &author);
    let time = i18n::time_of_day(ui.lang, ui.clock, &post.at);
    let id = proposal.id;
    let details = icon_button(ui, icons::INFO, SMALL)
        .on_press_at(move |area| Message::OpenMenu(Menu::Votes(id), Place::Beside(area)));
    let first = ui
        .row([
            Line::new(who)
                .size(size::SMALL + 0.5)
                .color(colors.muted)
                .into(),
            Line::new(time).size(size::TINY).color(colors.muted).into(),
            tip(ui, details, ui.say(Phrase::VotesTitle), Side::Top),
        ])
        .spacing(10.0);
    let matter = app.matter(place, &proposal.matter);
    let matter = ui
        .paragraph(matter, size::TITLE - 3.0, colors.ink)
        .font(DISPLAY);
    let mut content = Column::new()
        .push(first)
        .push(matter)
        .push(Space::new().height(10.0))
        .push(ballot(app, place, proposal, is_open))
        .push(Space::new().height(7.0))
        .push(ui.paragraph(status(app, proposal, outcome), size::SMALL, colors.muted))
        .align_x(ui.start())
        .max_width(MEASURE);
    if let Some(own) = stand(proposal, app.me).filter(|_| is_open && is_member(app, post)) {
        let vote = |phrase, stand, agrees| {
            let vote = keeping::Action::Vote(post.entry.conversation, proposal.id, agrees);
            let vote = Some(Message::Keeping(vote));
            named(
                phrase,
                verdict(ui, agrees, ui.say(phrase), own == stand, vote),
            )
        };
        let votes = [
            vote(Phrase::Agree, Stand::Agrees, true),
            vote(Phrase::Disagree, Stand::Disagrees, false),
        ];
        content = content
            .push(Space::new().height(8.0))
            .push(ui.row(votes).spacing(10.0));
    }
    if app.settings.appearance.details {
        content = content
            .push(Space::new().height(6.0))
            .push(voters(app, place, proposal).max_width(WIDTH - 40.0))
            .extend(origin::trace(app, &post.entry));
    }
    let color = match outcome {
        Outcome::Open => colors.line,
        Outcome::Accepted(_) => colors.good,
        Outcome::Rejected => colors.bad,
        Outcome::Expired => colors.muted,
    };
    let icon = container(icons::VOTE.view(18.0, color)).center_x(48.0);
    ui.row([icon.into(), content.into()])
        .spacing(14.0)
        .align_y(Top)
        .height(Shrink)
        .padding(ui.pad(22.0, EDGE, 6.0, INDENT))
        .into()
}

/// Everybody who can vote, with what they think and since when.
fn voters<'a>(
    app: &'a App,
    place: ConversationId,
    proposal: &Proposal,
) -> Column<'a, Message, iced::Theme, crate::render::Renderer> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let row = |peer: PeerId, says: Option<&Vote>| {
        let name = app.name_in(place, peer);
        let letter = letter_of(app, place, peer, 17.0).width(20.0).grounded();
        let name = if peer == app.me {
            ui.say(Phrase::You).to_owned()
        } else {
            name
        };
        let small = |text: String| Line::new(text).size(size::SMALL + 0.5);
        let (opinion, color) = match says {
            Some(vote) if vote.agrees => (Phrase::VoteAgrees, colors.good),
            Some(_) => (Phrase::VoteDisagrees, colors.bad),
            None => (Phrase::HasNotVoted, colors.muted),
        };
        let opinion = ui.say(opinion);
        let time = says.map(|vote| i18n::exactly(ui.lang, &i18n::local(vote.time), &ui.now()));
        let parts = [
            letter.into(),
            small(name).font(NAME).fill(ui.start()).into(),
            small(opinion.to_owned()).color(color).into(),
        ];
        let time = time.map(|time| small(time).into());
        let row = ui.row(parts.into_iter().chain(time)).spacing(10.0);
        Element::from(row.height(30.0))
    };
    let votes = proposal.votes.iter().map(|vote| row(vote.peer, Some(vote)));
    let others = proposal.undecided.iter().map(|peer| row(*peer, None));
    Column::with_children(votes.chain(others))
}

/// The same as a menu, for whoever does not want to see it all the time.
pub(super) fn votes(app: &App, id: OpId) -> Element<'_, Message> {
    let ui = &app.ui;
    let content = Column::new()
        .push(origin::title(ui, Phrase::VotesTitle))
        .width(WIDTH);
    let post = app.current().and_then(|chat| chat.post(id));
    let Some(post) = post else {
        return content.into();
    };
    let Content::Proposal(proposal) = &post.entry.content else {
        return content.into();
    };
    let place = post.entry.conversation;
    let needed = i18n::number(proposal.needed() as u64);
    let ends = i18n::exactly(ui.lang, &i18n::local(proposal.ends), &ui.now());
    content
        .push(container(voters(app, place, proposal)).padding([0.0, 20.0]))
        .push(Space::new().height(8.0))
        .push(fact(ui, Phrase::VotesNeeded, needed))
        .push(fact(ui, Phrase::VoteEnds, ends))
        .into()
}

/// How a vote stands. While it was on screen, its time may have run out.
fn outcome(proposal: &Proposal, now: Timestamp) -> Outcome {
    match proposal.outcome {
        Outcome::Open if now > proposal.ends => Outcome::Expired,
        outcome => outcome,
    }
}

fn is_member(app: &App, post: &Post) -> bool {
    let chat = app.chats.get(&post.entry.conversation);
    chat.is_some_and(|chat| chat.info.joined)
}

/// What somebody thinks of it, if they can vote.
fn stand(proposal: &Proposal, peer: PeerId) -> Option<Stand> {
    let sides = [
        (Stand::Agrees, &proposal.agree),
        (Stand::Undecided, &proposal.undecided),
        (Stand::Disagrees, &proposal.disagree),
    ];
    let found = sides.into_iter().find(|(_, side)| side.contains(&peer));
    found.map(|(stand, _)| stand)
}

fn ballot<'a>(
    app: &'a App,
    place: ConversationId,
    proposal: &Proposal,
    is_open: bool,
) -> Ballot<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let agree = proposal.agree.iter().map(|peer| (Stand::Agrees, peer));
    let undecided = proposal.undecided.iter();
    let undecided = undecided.map(|peer| (Stand::Undecided, peer));
    // Whoever was first is the closest to the end.
    let disagree = proposal.disagree.iter().rev();
    let disagree = disagree.map(|peer| (Stand::Disagrees, peer));
    let voters = agree.chain(undecided).chain(disagree);
    let voters = voters.map(|(stand, peer)| {
        let name = app.name_in(place, *peer);
        let letter = letter_of(app, place, *peer, LETTER).width(LETTER + 4.0);
        let letter = match stand {
            Stand::Agrees => letter.grounded(),
            Stand::Undecided => letter.grounded().color(colors.faint),
            // It hangs from the line.
            Stand::Disagrees => letter.color(colors.muted),
        };
        let name = if *peer == app.me {
            ui.say(Phrase::You).to_owned()
        } else {
            name
        };
        (stand, tip(ui, letter, name, Side::Top))
    });
    let needed = is_open.then(|| proposal.needed());
    Ballot::new(ui, voters.collect(), needed)
}

/// How it is going, or how it went.
fn status(app: &App, proposal: &Proposal, outcome: Outcome) -> String {
    let ui = &app.ui;
    let lang = ui.lang;
    let count = |phrase, some: &[PeerId]| {
        let some = i18n::number(some.len() as u64);
        i18n::tell(lang, phrase, &some, &i18n::number(proposal.voters() as u64))
    };
    match outcome {
        Outcome::Open => {
            let missing = proposal.needed().saturating_sub(proposal.agree.len());
            let ends = i18n::local(proposal.ends);
            let ends = i18n::moment(lang, ui.clock, &ends, &ui.now());
            let parts = [
                count(Phrase::AgreeOf, &proposal.agree),
                Counted::MoreVotes.say(lang, missing),
                ui.say(Phrase::Until).replace("{a}", &ends),
            ];
            lang.join(&parts)
        }
        Outcome::Accepted(_) => count(Phrase::RuleAccepted, &proposal.agree),
        Outcome::Rejected => count(Phrase::RuleRejected, &proposal.disagree),
        Outcome::Expired => ui.say(Phrase::RuleExpired).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use lanlah_engine::Matter;
    use lanlah_engine::wire::op::Rule;

    use super::*;

    #[test]
    fn time_runs_out_on_screen_as_well() {
        let day = |day: u64| Timestamp::from_millis(day * 86_400_000);
        let mut proposal = Proposal {
            id: OpId::from_bytes([1; 16]),
            place: day(1),
            author: PeerId::from_bytes([1; 32]),
            time: day(1),
            matter: Matter::Rule(Rule::Keep(None)),
            ends: day(4),
            agree: vec![PeerId::from_bytes([1; 32])],
            disagree: Vec::new(),
            undecided: vec![PeerId::from_bytes([2; 32])],
            votes: Vec::new(),
            outcome: Outcome::Open,
        };
        assert_eq!(outcome(&proposal, day(3)), Outcome::Open);
        assert_eq!(outcome(&proposal, day(5)), Outcome::Expired);
        proposal.outcome = Outcome::Accepted(day(2));
        assert_eq!(outcome(&proposal, day(5)), Outcome::Accepted(day(2)));
        assert_eq!(
            stand(&proposal, proposal.undecided[0]),
            Some(Stand::Undecided)
        );
        assert_eq!(stand(&proposal, PeerId::from_bytes([3; 32])), None);
    }
}
