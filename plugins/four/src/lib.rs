//! Four in a row, for two.
//!
//! A step is the number of a column. The author of the card begins with the second move: whoever
//! answers first makes the first one and plays against them. Everybody works out the same board
//! from the steps, so nobody has to be the referee.

use lanlah_plugin::*;

const COLUMNS: usize = 7;
const ROWS: usize = 6;

/// How a game stands.
struct Game<'a> {
    /// Who has a piece there, row by row from the top: the challenger or the author.
    board: [Option<usize>; COLUMNS * ROWS],
    /// The challenger, once there is one, and the author.
    players: [Option<&'a str>; 2],
    /// Whose turn it is.
    turn: usize,
    moves: usize,
    /// The four that have won.
    won: Option<[usize; 4]>,
}

impl<'a> Game<'a> {
    fn new(card: &'a Dealt) -> Self {
        let mut game = Self {
            board: [None; COLUMNS * ROWS],
            players: [None, Some(&card.author)],
            turn: 0,
            moves: 0,
            won: None,
        };
        for step in &card.steps {
            if let [column] = step.data[..] {
                game.play(&step.by, column.into());
            }
        }
        game
    }

    fn is_over(&self) -> bool {
        self.won.is_some() || self.moves == self.board.len()
    }

    /// Whether somebody can make the next move.
    fn may_play(&self, who: &str) -> bool {
        if self.is_over() {
            return false;
        }
        match self.players[self.turn] {
            Some(player) => player == who,
            // Nobody plays against themselves.
            None => self.players[1] != Some(who),
        }
    }

    /// Where a piece ends up. Nothing if the column is full.
    fn bottom(&self, column: usize) -> Option<usize> {
        let places = (0..ROWS).rev().map(|row| row * COLUMNS + column);
        places
            .into_iter()
            .find(|place| self.board[*place].is_none())
    }

    /// Makes a move, unless it makes no sense.
    fn play(&mut self, who: &'a str, column: usize) {
        if column >= COLUMNS || !self.may_play(who) {
            return;
        }
        let Some(place) = self.bottom(column) else {
            return;
        };
        self.players[self.turn] = Some(who);
        self.board[place] = Some(self.turn);
        self.moves += 1;
        self.won = self.line_through(place);
        self.turn = 1 - self.turn;
    }

    fn line_through(&self, place: usize) -> Option<[usize; 4]> {
        let owner = self.board[place]?;
        let (row, column) = ((place / COLUMNS) as i32, (place % COLUMNS) as i32);
        let at = |row: i32, column: i32| {
            let is_inside =
                (0..ROWS as i32).contains(&row) && (0..COLUMNS as i32).contains(&column);
            let place = is_inside.then(|| row as usize * COLUMNS + column as usize)?;
            (self.board[place] == Some(owner)).then_some(place)
        };
        for (down, across) in [(0, 1), (1, 0), (1, 1), (1, -1)] {
            for start in -3..=0 {
                let line = [0, 1, 2, 3].map(|step| {
                    at(
                        row + (start + step) * down,
                        column + (start + step) * across,
                    )
                });
                if let [Some(a), Some(b), Some(c), Some(d)] = line {
                    return Some([a, b, c, d]);
                }
            }
        }
        None
    }
}

struct Four;

impl Plugin for Four {
    fn start() -> Result<Self, String> {
        Ok(Self)
    }

    fn act(&mut self, deed: Deed) {
        if let (Some(chat), "four") = (deed.chat(), deed.name.as_str()) {
            let text = say(&[
                ("en", "🔴 Who plays four in a row with me?"),
                ("ar", "🔴 من يلعب معي أربعة في صف؟"),
            ]);
            let card = Card {
                kind: "game".to_owned(),
                data: Vec::new(),
            };
            complain(messages::deal(chat, text, &card));
        }
    }

    fn draw_card(&mut self, card: &Dealt) -> Drawing {
        let game = Game::new(card);
        let may_play = card.is_open && game.may_play(&card.me);
        let squares = game.board.iter().enumerate().map(|(place, owner)| {
            let is_winner = game.won.is_some_and(|won| won.contains(&place));
            Square {
                // Both can be told apart without any colour.
                text: match owner {
                    Some(0) => "●",
                    Some(_) => "○",
                    None => "",
                }
                .to_owned(),
                tone: if is_winner { Tone::Loud } else { Tone::Plain },
                is_free: may_play && game.bottom(place % COLUMNS).is_some(),
            }
        });
        let squares = squares.collect();
        let drawing = Drawing::new().row(|row| {
            let mut row = row.text("●");
            row = match game.players[0] {
                Some(player) => row.person(player),
                None => row.quiet(say(&[("en", "Whoever wants to"), ("ar", "من يرغب")])),
            };
            row.text("○").person(&*card.author)
        });
        drawing
            .board("column", COLUMNS as u32, squares)
            .row(|row| match game.won {
                Some(won) => {
                    let winner = game.board[won[0]].and_then(|winner| game.players[winner]);
                    row.say(Tone::Loud, say(&[("en", "Won by"), ("ar", "الفائز")]))
                        .person(winner.unwrap_or_default())
                }
                None if game.is_over() => {
                    row.text(say(&[("en", "Nobody has won"), ("ar", "لم يفز أحد")]))
                }
                None if may_play && game.moves == 0 => row.say(
                    Tone::Loud,
                    say(&[("en", "Press a column to play"), ("ar", "اضغط عمودًا لتلعب")]),
                ),
                None if may_play => {
                    row.say(Tone::Loud, say(&[("en", "Your turn"), ("ar", "دورك")]))
                }
                None => match game.players[game.turn] {
                    Some(player) => row
                        .quiet(say(&[("en", "Next is"), ("ar", "الدور على")]))
                        .person(player),
                    None => row.quiet(say(&[
                        ("en", "Waiting for somebody"),
                        ("ar", "بانتظار لاعب آخر"),
                    ])),
                },
            })
    }

    fn press(&mut self, card: &Dealt, _: &str, value: Option<&str>) -> Option<Vec<u8>> {
        let place: usize = value?.parse().ok()?;
        let game = Game::new(card);
        let column = place % COLUMNS;
        let is_fine = game.may_play(&card.me) && game.bottom(column).is_some();
        is_fine.then(|| vec![column as u8])
    }
}

export!(Four);

#[cfg(test)]
mod tests {
    use super::*;

    fn card(moves: &[(&str, u8)]) -> Dealt {
        let steps = moves.iter().map(|(by, column)| Step {
            by: (*by).to_owned(),
            at: 0,
            data: vec![*column],
        });
        Dealt {
            id: String::new(),
            author: "a".to_owned(),
            me: "b".to_owned(),
            is_open: true,
            card: Card {
                kind: "game".to_owned(),
                data: Vec::new(),
            },
            steps: steps.collect(),
        }
    }

    #[test]
    fn whoever_answers_first_plays() {
        // The author cannot begin, and nobody else can join later.
        let card = card(&[("a", 0), ("b", 3), ("c", 3), ("b", 3), ("a", 3), ("a", 4)]);
        let game = Game::new(&card);
        assert_eq!((game.players, game.moves), ([Some("b"), Some("a")], 2));
        assert_eq!((game.board[38], game.board[31]), (Some(0), Some(1)));
        assert!(game.may_play("b") && !game.may_play("a") && !game.may_play("c"));
    }

    #[test]
    fn four_win_in_every_direction() {
        for moves in [
            vec![0, 0, 1, 1, 2, 2, 3],
            vec![0, 1, 0, 1, 0, 1, 0],
            vec![0, 1, 1, 2, 2, 3, 2, 3, 3, 6, 3],
            vec![6, 5, 5, 4, 4, 3, 4, 3, 3, 0, 3],
        ] {
            let players = ["b", "a"].into_iter().cycle();
            let moves: Vec<_> = players.zip(moves).collect();
            let card = card(&moves);
            let game = Game::new(&card);
            assert_eq!(game.moves, moves.len());
            assert!(
                game.won.is_some_and(|won| game.board[won[0]] == Some(0)),
                "{moves:?}"
            );
            assert!(!game.may_play("a") && !game.may_play("b"));
        }
    }

    #[test]
    fn a_full_column_takes_nothing() {
        let moves: Vec<_> = (0..8).map(|n| (["b", "a"][n % 2], 0)).collect();
        let card = card(&moves);
        let game = Game::new(&card);
        assert_eq!((game.moves, game.bottom(0)), (6, None));
        assert!(game.may_play("b"));
    }
}
