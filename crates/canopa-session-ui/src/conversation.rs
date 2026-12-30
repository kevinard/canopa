//! What the system says during one authentication attempt, beside its questions.

#[derive(Default)]
pub struct Said {
    /// Said before the first response: how to continue, or why none will do.
    instructions: Option<String>,
    /// Said since the last response.
    latest: Option<String>,
    answered: bool,
}
impl Said {
    /// Add a message. Returns all there is to show for the current step.
    pub fn say(&mut self, text: String) -> String {
        let text = match self.latest.take() {
            Some(earlier) => format!("{earlier}\n{text}"),
            None => text,
        };
        self.latest = Some(text.clone());
        text
    }
    /// A response was sent.
    pub fn answered(&mut self) {
        let before = self.latest.take();
        if !std::mem::replace(&mut self.answered, true) {
            self.instructions = before;
        }
    }
    /// Why the attempt failed, for the next one to start over: what the system
    /// said about the last response, else `reason` with the instructions, which
    /// can tell that the account is locked. `password` is whether that response
    /// was one.
    pub fn refusal(&mut self, password: bool, reason: String) -> String {
        let said = std::mem::take(self);
        let reason = if password {
            reason
        } else {
            fl!("session-not-accepted")
        };
        match (said.latest, said.instructions) {
            (Some(latest), _) => latest,
            (None, Some(instructions)) => format!("{reason}\n{instructions}"),
            (None, None) => reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_keeps_what_the_system_said_about_it() {
        let wrong = || "Incorrect password.".to_owned();
        assert_eq!(Said::default().refusal(true, wrong()), wrong());

        let mut locked = Said::default();
        locked.say("The account is locked.".into());
        assert_eq!(
            locked.say("10 minutes left.".into()),
            "The account is locked.\n10 minutes left."
        );
        locked.answered();
        assert_eq!(
            locked.refusal(true, wrong()),
            "Incorrect password.\nThe account is locked.\n10 minutes left."
        );
        // The next attempt starts with nothing said.
        assert_eq!(locked.refusal(true, wrong()), wrong());

        let mut expired = Said::default();
        expired.say("Touch the key.".into());
        expired.answered();
        expired.say("The key has expired.".into());
        assert_eq!(expired.refusal(true, wrong()), "The key has expired.");

        let mut code = Said::default();
        code.answered();
        assert_ne!(code.refusal(false, wrong()), wrong());
    }
}
