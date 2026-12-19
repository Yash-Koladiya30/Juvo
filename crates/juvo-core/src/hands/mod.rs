//! Carries out approved actions: accessibility first, raw input only when
//! the approval allows it. Accepts nothing but a guard [`Approval`].

use std::time::{Duration, Instant};

use crate::action::{parse_chord, Action, Target, WaitUntil};
use crate::eyes::NumberedElement;
use crate::guard::Approval;
use crate::platform::{
    AppRef, ElementAction, ElementActionKind as K, Key, MouseButton, OverlayItem, OverlayScene,
    Platform, PlatformError, Point,
};
use crate::stop::StopToken;

/// Which OS's shortcut conventions to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    MacOs,
    Windows,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Windows
        }
    }
}

/// How an action was carried out (for the audit log and the Juvo Bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Accessibility,
    /// Input sent only to the target process; pointer and focus untouched.
    TargetedInput,
    RawInput,
    AppControl,
    /// Nothing touched other apps (say, done, delay).
    Internal,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Acted(Via),
    Said(String),
    Finished(String),
    /// The caller must watch the screen until this element text appears.
    WaitForElement {
        text: String,
        timeout: Duration,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HandsError {
    #[error("approval expired; check the action again")]
    Expired,
    #[error("this needs the real mouse or keyboard, which was not allowed")]
    NeedsRawInput,
    #[error("stopped")]
    Stopped,
    #[error("the target changed since the screen was read; look again")]
    StaleTarget,
    #[error("that element is disabled; something else has to be done first")]
    Disabled,
    #[error(transparent)]
    Platform(#[from] PlatformError),
}

pub struct Hands<'p> {
    platform: &'p dyn Platform,
    os: Os,
    stop: StopToken,
    /// Focus Halo pause before each targeted action (0 with reduce-motion).
    halo: Duration,
}

/// Common shortcuts written with Ctrl that use Cmd on macOS.
const MAC_CMD_LETTERS: &[char] = &[
    'a', 'c', 'v', 'x', 'z', 'y', 's', 'f', 'n', 'o', 'p', 't', 'w', 'q', 'r', 'l',
];

/// Applies the OS's shortcut convention: Ctrl+C → Cmd+C on macOS.
pub fn map_chord_for_os(keys: &[Key], os: Os) -> Vec<Key> {
    let is_ctrl_letter = keys.len() == 2
        && keys[0] == Key::Ctrl
        && matches!(keys[1], Key::Char(c) if MAC_CMD_LETTERS.contains(&c));
    if os == Os::MacOs && is_ctrl_letter {
        vec![Key::Meta, keys[1]]
    } else {
        keys.to_vec()
    }
}

impl<'p> Hands<'p> {
    pub fn new(platform: &'p dyn Platform, stop: StopToken) -> Self {
        Self {
            platform,
            os: Os::current(),
            stop,
            halo: Duration::from_millis(300),
        }
    }

    pub fn with_halo(mut self, halo: Duration) -> Self {
        self.halo = halo;
        self
    }

    pub fn with_os(mut self, os: Os) -> Self {
        self.os = os;
        self
    }

    /// Preview/Teach: shows the Focus Halo on a target without acting.
    /// Needs no approval because it changes nothing in other apps.
    pub fn show(&self, target: &NumberedElement) -> Result<(), HandsError> {
        self.platform.show_overlay(&OverlayScene {
            items: vec![OverlayItem::Halo {
                rect: target.bounds,
            }],
        })?;
        let r = self.sleep(self.halo);
        let _ = self.platform.clear_overlay();
        r
    }

    /// Runs an approved system command (volume, media, lock, screenshot).
    pub fn system(&self, approval: &crate::guard::SystemApproval) -> Result<Outcome, HandsError> {
        self.check_stop()?;
        self.platform.system(approval.command())?;
        Ok(Outcome::Acted(Via::Internal))
    }

    pub fn execute(&self, approval: &Approval) -> Result<Outcome, HandsError> {
        if approval.is_expired() {
            return Err(HandsError::Expired);
        }
        if self.stop.is_stopped() {
            return Err(HandsError::Stopped);
        }
        let raw = approval.raw_input_allowed();
        let pid = approval.targeted_pid();
        let fresh = match approval.target() {
            Some(el) => Some(self.refresh(el)?),
            None => None,
        };
        let target = fresh.as_ref();
        match approval.action() {
            Action::Say { text } => Ok(Outcome::Said(text.clone())),
            Action::Done { summary } => Ok(Outcome::Finished(summary.clone())),
            Action::Wait {
                until: WaitUntil::Delay { ms },
                ..
            } => {
                self.sleep(Duration::from_millis((*ms).into()))?;
                Ok(Outcome::Acted(Via::Internal))
            }
            Action::Wait {
                until: WaitUntil::Element { element },
                timeout_ms,
                ..
            } => Ok(Outcome::WaitForElement {
                text: element.clone(),
                timeout: Duration::from_millis((*timeout_ms).into()),
            }),
            Action::Open { app, .. } => {
                self.platform.launch(&AppRef::Name(app.clone()))?;
                Ok(Outcome::Acted(Via::AppControl))
            }
            Action::Quit { app, .. } => {
                self.platform.quit(&AppRef::Name(app.clone()))?;
                Ok(Outcome::Acted(Via::AppControl))
            }
            Action::Click { target: t, .. } => self.halo_then(target, || match (t, target) {
                (_, Some(el)) if el.click_action().is_some() => {
                    let action = el.click_action().unwrap_or(ElementAction::Press);
                    self.platform.perform(el.handle, &action)?;
                    Ok(Via::Accessibility)
                }
                (Target::Element { .. }, Some(el)) if !raw && pid.is_some() => {
                    self.platform.targeted_click(
                        pid.unwrap_or_default(),
                        el.bounds.center(),
                        MouseButton::Left,
                        1,
                    )?;
                    Ok(Via::TargetedInput)
                }
                _ if !raw => Err(HandsError::NeedsRawInput),
                (Target::Point { x, y }, _) => {
                    self.platform
                        .click(Point::new(*x, *y), MouseButton::Left, 1)?;
                    Ok(Via::RawInput)
                }
                (Target::Element { .. }, Some(el)) => {
                    self.platform
                        .click(el.bounds.center(), MouseButton::Left, 1)?;
                    Ok(Via::RawInput)
                }
                (Target::Element { .. }, None) => Err(PlatformError::ElementGone.into()),
            }),
            Action::Type { text, .. } => self.halo_then(target, || {
                if let Some(el) = target.filter(|el| el.actions.contains(&K::SetValue)) {
                    self.platform
                        .perform(el.handle, &ElementAction::SetValue(text.clone()))?;
                    return Ok(Via::Accessibility);
                }
                if !raw {
                    let Some(pid) = pid else {
                        return Err(HandsError::NeedsRawInput);
                    };
                    if let Some(el) = target {
                        if el.actions.contains(&K::Focus) {
                            self.platform.perform(el.handle, &ElementAction::Focus)?;
                        } else {
                            self.platform.targeted_click(
                                pid,
                                el.bounds.center(),
                                MouseButton::Left,
                                1,
                            )?;
                        }
                    }
                    self.check_stop()?;
                    self.platform.targeted_type_text(pid, text)?;
                    return Ok(Via::TargetedInput);
                }
                if let Some(el) = target {
                    if el.actions.contains(&K::Focus) {
                        self.platform.perform(el.handle, &ElementAction::Focus)?;
                    } else {
                        self.platform
                            .click(el.bounds.center(), MouseButton::Left, 1)?;
                    }
                }
                self.check_stop()?;
                self.platform.type_text(text)?;
                Ok(Via::RawInput)
            }),
            Action::Key { keys, .. } => {
                let chord =
                    parse_chord(keys).map_err(|_| PlatformError::ActionUnsupported("key chord"))?;
                let chord = map_chord_for_os(&chord, self.os);
                if raw {
                    self.platform.key_chord(&chord)?;
                    Ok(Outcome::Acted(Via::RawInput))
                } else if let Some(pid) = pid {
                    self.platform.targeted_key_chord(pid, &chord)?;
                    Ok(Outcome::Acted(Via::TargetedInput))
                } else {
                    Err(HandsError::NeedsRawInput)
                }
            }
            Action::Scroll {
                direction, amount, ..
            } => self.halo_then(target, || {
                if let Some(el) = target.filter(|el| el.actions.contains(&K::Scroll)) {
                    let a = ElementAction::Scroll {
                        direction: *direction,
                        amount: *amount,
                    };
                    self.platform.perform(el.handle, &a)?;
                    return Ok(Via::Accessibility);
                }
                let at = match target {
                    Some(el) => el.bounds.center(),
                    None => self.primary_center()?,
                };
                if raw {
                    self.platform.scroll(at, *direction, *amount)?;
                    Ok(Via::RawInput)
                } else if let Some(pid) = pid {
                    self.platform
                        .targeted_scroll(pid, at, *direction, *amount)?;
                    Ok(Via::TargetedInput)
                } else {
                    Err(HandsError::NeedsRawInput)
                }
            }),
        }
    }

    /// Shows the Focus Halo on the target, waits, acts, then clears it.
    fn halo_then(
        &self,
        target: Option<&NumberedElement>,
        act: impl FnOnce() -> Result<Via, HandsError>,
    ) -> Result<Outcome, HandsError> {
        if let Some(el) = target {
            self.platform.show_overlay(&OverlayScene {
                items: vec![OverlayItem::Halo { rect: el.bounds }],
            })?;
            if let Err(e) = self.sleep(self.halo) {
                let _ = self.platform.clear_overlay();
                return Err(e);
            }
        }
        let result = act();
        if target.is_some() {
            let _ = self.platform.clear_overlay();
        }
        result.map(Outcome::Acted)
    }

    /// Re-reads the target just before acting. Refuses if it is gone, was
    /// renamed or is disabled; follows it if it only moved.
    fn refresh(&self, el: &NumberedElement) -> Result<NumberedElement, HandsError> {
        let now = match self.platform.describe(el.handle) {
            Ok(s) => s,
            Err(PlatformError::ElementGone) => return Err(HandsError::StaleTarget),
            Err(e) => return Err(e.into()),
        };
        if now.name.trim() != el.name.trim() {
            return Err(HandsError::StaleTarget);
        }
        if !now.enabled {
            return Err(HandsError::Disabled);
        }
        let mut el = el.clone();
        if let Some(b) = now.bounds.filter(|b| !b.is_empty()) {
            el.bounds = b;
        }
        Ok(el)
    }

    fn check_stop(&self) -> Result<(), HandsError> {
        if self.stop.is_stopped() {
            Err(HandsError::Stopped)
        } else {
            Ok(())
        }
    }

    /// Sleeps in small slices so a stop interrupts it quickly.
    fn sleep(&self, total: Duration) -> Result<(), HandsError> {
        let end = Instant::now() + total;
        loop {
            self.check_stop()?;
            let now = Instant::now();
            if now >= end {
                return Ok(());
            }
            std::thread::sleep((end - now).min(Duration::from_millis(20)));
        }
    }

    fn primary_center(&self) -> Result<Point, HandsError> {
        let displays = self.platform.displays()?;
        let d = displays
            .iter()
            .find(|d| d.primary)
            .or(displays.first())
            .ok_or_else(|| PlatformError::NotFound("display".into()))?;
        Ok(d.bounds.center())
    }
}

#[cfg(test)]
mod tests;
