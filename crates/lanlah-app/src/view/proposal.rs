//! A rule that somebody has proposed, and what everybody thinks of it.

use iced::widget::{Column, Space, container};
use iced::{Shrink, Top};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Outcome, Proposal};

use super::INDENT;
use crate::app::chat::Post;
use crate::app::{App, Message, keeping};
use crate::ui::ballot::{Ballot, LETTER, Stand};
use crate::ui::controls::{Side, segmented, tip};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::switchboard::EDGE;
use crate::ui::theme::{DISPLAY, size};
use crate::ui::{Element, icons};

/// Longest line for a vote.
const MEASURE: f32 = 560.0;

pub(super) fn view<'a>(app: &'a App, post: &Post, proposal: &Proposal) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let is_open = proposal.outcome == Outcome::Open;
    let who = if proposal.author == app.me {
        ui.say(Phrase::ProposedByYou).to_owned()
    } else {
        i18n::tell(ui.lang, Phrase::Proposes, &app.name(proposal.author), "")
    };
    let time = i18n::time_of_day(ui.lang, ui.clock, &post.at);
    let first = ui
        .row([
            Line::new(who)
                .size(size::SMALL + 0.5)
                .color(colors.muted)
                .into(),
            Line::new(time).size(size::TINY).color(colors.muted).into(),
        ])
        .spacing(10.0);
    let rule = keeping::rule(ui.lang, proposal.rule);
    let rule = ui
        .paragraph(rule, size::TITLE - 3.0, colors.ink)
        .font(DISPLAY);
    let mut content = Column::new()
        .push(first)
        .push(rule)
        .push(Space::new().height(10.0))
        .push(ballot(app, proposal))
        .push(Space::new().height(7.0))
        .push(ui.paragraph(status(app, proposal), size::SMALL, colors.muted))
        .align_x(ui.start())
        .max_width(MEASURE);
    if let Some(own) = stand(proposal, app.me).filter(|_| is_open && is_member(app, post)) {
        let vote = |phrase, stand, agrees| {
            let vote = keeping::Action::Vote(post.entry.conversation, proposal.id, agrees);
            (ui.say(phrase), own == stand, Message::Keeping(vote))
        };
        content = content.push(Space::new().height(3.0)).push(segmented(
            ui,
            [
                vote(Phrase::Agree, Stand::Agrees, true),
                vote(Phrase::Disagree, Stand::Disagrees, false),
            ],
        ));
    }
    let color = if is_open { colors.line } else { colors.muted };
    let icon = container(icons::VOTE.view(18.0, color)).center_x(48.0);
    ui.row([icon.into(), content.into()])
        .spacing(14.0)
        .align_y(Top)
        .height(Shrink)
        .padding(ui.pad(22.0, EDGE, 6.0, INDENT))
        .into()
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

fn ballot<'a>(app: &'a App, proposal: &Proposal) -> Ballot<'a, Message> {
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
        let name = app.name(*peer);
        let letter = Letter::person(ui, &name, LETTER).width(LETTER + 4.0);
        let letter = match stand {
            Stand::Agrees => letter.grounded().color(colors.ink),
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
    let is_open = proposal.outcome == Outcome::Open;
    let needed = is_open.then(|| proposal.needed());
    Ballot::new(ui, voters.collect(), needed)
}

/// How it is going, or how it went.
fn status(app: &App, proposal: &Proposal) -> String {
    let ui = &app.ui;
    let lang = ui.lang;
    let count = |phrase, some: &[PeerId]| {
        let some = i18n::number(some.len() as u64);
        i18n::tell(lang, phrase, &some, &i18n::number(proposal.voters() as u64))
    };
    match proposal.outcome {
        Outcome::Open => {
            let missing = proposal.needed().saturating_sub(proposal.agree.len());
            let ends = i18n::local(proposal.ends);
            let ends = i18n::moment(lang, ui.clock, &ends, &ZonedDateTime::now());
            let parts = [
                count(Phrase::AgreeOf, &proposal.agree),
                Counted::MoreVotes.say(lang, missing),
                ui.say(Phrase::Until).replace("{a}", &ends),
            ];
            parts.join(lang.pick(", ", "، "))
        }
        Outcome::Accepted(_) => count(Phrase::RuleAccepted, &proposal.agree),
        Outcome::Rejected => count(Phrase::RuleRejected, &proposal.disagree),
        Outcome::Expired => ui.say(Phrase::RuleExpired).to_owned(),
    }
}
