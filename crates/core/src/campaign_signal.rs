//! Compatibility adapter for explicit campaign status markers.
//! Parsing is not authorization: only a durably completed, current response
//! may be considered by a separately authorized campaign controller.

/// One requested outcome from a completed campaign response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignSignal {
    /// Request one bounded continuation.
    Continue,
    /// Report completion.
    AllDone,
    /// Require human verification.
    QaRequired,
    /// Require human input.
    InputRequired,
    /// Report a blocker.
    Blocked,
    /// Request a durable context checkpoint and successor review.
    ContextLimit,
    /// Request a wait; None selects the operator's configured default.
    Waiting(Option<u32>),
}

/// A parsed proposal, including an optional milestone annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalProposal {
    /// Requested next state, not an authorized action.
    pub signal: CampaignSignal,
    /// Whether a separate milestone paragraph directly precedes the status.
    pub milestone: bool,
}

/// Why a response cannot be treated as a valid campaign proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalError {
    /// No standalone status candidate.
    Missing,
    /// Unrecognized or malformed status.
    Invalid,
    /// More than one candidate or milestone.
    Multiple,
    /// Status or milestone is not in the required paragraph position.
    NonFinal,
    /// Unclosed or unsupported fenced content.
    Ambiguous,
}

fn decode(line: &str) -> Result<CampaignSignal, SignalError> {
    let signal = match line {
        "[[CONTINUE]]" => CampaignSignal::Continue,
        "[[ALL_DONE]]" => CampaignSignal::AllDone,
        "[[QA_REQUIRED]]" => CampaignSignal::QaRequired,
        "[[INPUT_REQUIRED]]" => CampaignSignal::InputRequired,
        "[[BLOCKED]]" => CampaignSignal::Blocked,
        "[[CONTEXT_LIMIT]]" => CampaignSignal::ContextLimit,
        "[[WAITING]]" => CampaignSignal::Waiting(None),
        _ => {
            let duration = line
                .strip_prefix("[[WAITING: ")
                .and_then(|value| value.strip_suffix("]]"))
                .ok_or(SignalError::Invalid)?;
            let (digits, unit) = duration.split_at(
                duration.len().checked_sub(1).ok_or(SignalError::Invalid)?,
            );
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(SignalError::Invalid);
            }
            let scale = match unit {
                "s" => 1,
                "m" => 60,
                "h" => 3600,
                _ => return Err(SignalError::Invalid),
            };
            let seconds = digits
                .parse::<u32>()
                .ok()
                .and_then(|value| value.checked_mul(scale))
                .filter(|value| (1..=86_400).contains(value))
                .ok_or(SignalError::Invalid)?;
            CampaignSignal::Waiting(Some(seconds))
        }
    };
    Ok(signal)
}

/// Parse only explicit, unindented standalone final paragraphs.
/// Fenced examples are ignored. Indented/quoted/formatted markers never
/// authorize work. Unknown or conflicting candidates fail closed.
///
/// # Errors
/// Returns a typed reason when the response is not a valid proposal.
pub fn parse_completed_response(text: &str) -> Result<SignalProposal, SignalError> {
    let lines: Vec<_> = text.lines().collect();
    let mut fence: Option<(u8, usize)> = None;
    let mut status = None;
    let mut milestone = None;
    let mut last = None;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        last = Some(i);
        let opening = line.trim_start_matches(' ');
        let indent = line.len() - opening.len();
        let bytes = opening.as_bytes();
        let first = bytes.first().copied().unwrap_or_default();
        let count = bytes.iter().take_while(|&&byte| byte == first).count();
        if let Some((kind, width)) = fence {
            if indent <= 3 && first == kind && count >= width && opening[count..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if indent <= 3 && matches!(first, b'\x60' | b'~') && count >= 3 {
            fence = Some((first, count));
            continue;
        }
        if line.starts_with("[[") {
            if i > 0 && !lines[i - 1].trim().is_empty() {
                return Err(SignalError::NonFinal);
            }
            if trimmed == "[[MILESTONE]]" {
                if milestone.replace(i).is_some() {
                    return Err(SignalError::Multiple);
                }
            } else {
                if status.is_some() {
                    return Err(SignalError::Multiple);
                }
                // Avoid slicing a non-ASCII duration suffix at a byte boundary.
                if !trimmed.is_ascii() {
                    return Err(SignalError::Invalid);
                }
                status = Some((i, decode(trimmed)?));
            }
        }
    }
    if fence.is_some() {
        return Err(SignalError::Ambiguous);
    }
    let (i, signal) = status.ok_or(SignalError::Missing)?;
    if last != Some(i) {
        return Err(SignalError::NonFinal);
    }
    if let Some(m) = milestone {
        if m >= i || lines[m + 1..i].iter().any(|line| !line.trim().is_empty()) {
            return Err(SignalError::NonFinal);
        }
    }
    Ok(SignalProposal {
        signal,
        milestone: milestone.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_statuses_and_wait_bounds() {
        for (text, signal) in [
            ("[[CONTINUE]]", CampaignSignal::Continue),
            ("[[ALL_DONE]]", CampaignSignal::AllDone),
            ("[[QA_REQUIRED]]", CampaignSignal::QaRequired),
            ("[[INPUT_REQUIRED]]", CampaignSignal::InputRequired),
            ("[[BLOCKED]]", CampaignSignal::Blocked),
            ("[[CONTEXT_LIMIT]]", CampaignSignal::ContextLimit),
            ("[[WAITING]]", CampaignSignal::Waiting(None)),
            ("[[WAITING: 1s]]", CampaignSignal::Waiting(Some(1))),
            ("[[WAITING: 5m]]", CampaignSignal::Waiting(Some(300))),
            ("[[WAITING: 24h]]", CampaignSignal::Waiting(Some(86_400))),
        ] {
            assert_eq!(
                parse_completed_response(text),
                Ok(SignalProposal {
                    signal,
                    milestone: false
                })
            );
        }
        for text in [
            "[[WAITING: 0s]]",
            "[[WAITING: 25h]]",
            "[[WAITING: 4294967295h]]",
            "[[WAITING: 1é]]",
            "[[WAITING: -2m]]",
            "[[WAITING: 1.5m]]",
        ] {
            assert_eq!(parse_completed_response(text), Err(SignalError::Invalid));
        }
    }

    #[test]
    fn exact_final_paragraph_and_milestone() {
        assert_eq!(
            parse_completed_response("Work recorded.\n\n[[MILESTONE]]\n\n[[CONTINUE]]\n"),
            Ok(SignalProposal {
                signal: CampaignSignal::Continue,
                milestone: true
            })
        );
        for text in [
            "> [[CONTINUE]]",
            "**[[CONTINUE]]**",
            "    [[CONTINUE]]",
            "`[[CONTINUE]]`",
            "```text\n[[CONTINUE]]\n```",
        ] {
            assert_eq!(parse_completed_response(text), Err(SignalError::Missing));
        }
        assert_eq!(
            parse_completed_response("Text\n[[CONTINUE]]"),
            Err(SignalError::NonFinal)
        );
        assert_eq!(
            parse_completed_response("[[CONTINUE]]\n\nMore text"),
            Err(SignalError::NonFinal)
        );
        assert_eq!(
            parse_completed_response("[[CONTINUE]]\n\n[[ALL_DONE]]"),
            Err(SignalError::Multiple)
        );
        assert_eq!(
            parse_completed_response("[[MILESTONE]]\n\nText\n\n[[CONTINUE]]"),
            Err(SignalError::NonFinal)
        );
        assert_eq!(
            parse_completed_response("```text\n[[CONTINUE]]"),
            Err(SignalError::Ambiguous)
        );
    }
}
