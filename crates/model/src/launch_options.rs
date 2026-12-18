//! Launch options, as Steam reads them: `%command%` stands for the command that runs the game,
//! so a wrapper goes before it (`gamemoderun %command%`) and the game's own
//! arguments after it. `NAME=value` words at the very start set the environment. Without
//! `%command%`, every word is an argument for the game.
//!
//! Words split as a shell splits them: quotes keep spaces in a word. Nothing runs through a
//! shell.

use std::ffi::OsString;

use crate::launch::GameCommand;

pub const COMMAND: &str = "%command%";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OptionsError {
    #[error("a quote is not closed")]
    Unclosed,
    #[error("%command% must be a word of its own")]
    CommandInsideWord,
    #[error("%command% may appear only once")]
    CommandTwice,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    /// `NAME=value` at the start, before `%command%`.
    pub env: Vec<(String, String)>,
    /// The program and its words that wrap the game.
    pub wrapper: Vec<String>,
    /// Words for the game itself, after its own.
    pub game_args: Vec<String>,
}

impl LaunchOptions {
    pub fn parse(text: &str) -> Result<Self, OptionsError> {
        let words = shlex::split(text).ok_or(OptionsError::Unclosed)?;
        let at = words.iter().position(|w| w == COMMAND);
        if words.iter().any(|w| w != COMMAND && w.contains(COMMAND)) {
            return Err(OptionsError::CommandInsideWord);
        }
        let Some(at) = at else {
            return Ok(LaunchOptions {
                game_args: words,
                ..Default::default()
            });
        };
        if words[at + 1..].iter().any(|w| w == COMMAND) {
            return Err(OptionsError::CommandTwice);
        }
        let mut before = words[..at].iter().peekable();
        let mut env = Vec::new();
        while let Some((name, value)) = before.peek().and_then(|w| assignment(w)) {
            env.push((name.to_owned(), value.to_owned()));
            before.next();
        }
        Ok(LaunchOptions {
            env,
            wrapper: before.cloned().collect(),
            game_args: words[at + 1..].to_vec(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.env.is_empty() && self.wrapper.is_empty() && self.game_args.is_empty()
    }

    /// `command` with these options applied: wrapped, with more arguments and environment.
    pub fn apply(&self, command: GameCommand) -> GameCommand {
        let GameCommand {
            program,
            mut args,
            dir,
            mut env,
            prefix,
        } = command;
        args.extend(self.game_args.iter().map(OsString::from));
        env.extend(
            self.env
                .iter()
                .map(|(k, v)| (OsString::from(k), OsString::from(v))),
        );
        let (program, args) = match self.wrapper.split_first() {
            None => (program, args),
            Some((wrapper, words)) => {
                let mut all: Vec<OsString> = words.iter().map(OsString::from).collect();
                all.push(program);
                all.extend(args);
                (OsString::from(wrapper), all)
            }
        };
        GameCommand {
            program,
            args,
            dir,
            env,
            prefix,
        }
    }
}

/// `NAME=value`, where NAME is a shell variable name.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    ((first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_'))
    .then_some((name, value))
}
