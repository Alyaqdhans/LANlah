//! What somebody calls themselves, in a form that others can pass on.
//!
//! In a group, not everybody is connected to everybody else. Messages still get around, because
//! others hand them on, and so do names: everybody signs their own.

use serde::{Deserialize, Serialize};

use crate::control::Profile;
use crate::id::PeerId;
use crate::identity::{Identity, Signature};
use crate::op::Timestamp;

/// The most nameplates in one message.
pub const MAX_NAMEPLATES: usize = 512;

/// What somebody calls themselves, signed by them. So it does not matter who passes it on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nameplate {
    /// Whose it is.
    pub peer: PeerId,
    /// How they present themselves.
    pub profile: Profile,
    /// When they wrote it. A newer one takes the place of an older one.
    pub time: Timestamp,
    /// Proves that it is theirs.
    signature: Signature,
}

impl Nameplate {
    /// Signs what the user calls themselves.
    #[must_use]
    pub fn new(identity: &Identity, profile: Profile, time: Timestamp) -> Self {
        let peer = identity.peer();
        let profile = profile.sanitized();
        let signature = identity.sign(&digest(peer, &profile, time));
        Self {
            peer,
            profile,
            time,
            signature,
        }
    }

    /// Whether the person has really written it, and keeps to the limits of a profile.
    #[must_use]
    pub fn is_genuine(&self) -> bool {
        let is_tame =
            !self.profile.name.is_empty() && self.profile.clone().sanitized() == self.profile;
        let digest = || digest(self.peer, &self.profile, self.time);
        is_tame && self.signature.verify(&self.peer, &digest())
    }
}

/// What is signed.
fn digest(peer: PeerId, profile: &Profile, time: Timestamp) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key("lanlah 2026 nameplate");
    hasher.update(peer.as_bytes());
    hasher.update(&time.as_raw().to_le_bytes());
    for text in [&profile.name, &profile.about] {
        hasher.update(&(text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    }
    if let Some(avatar) = &profile.avatar {
        hasher.update(avatar.as_bytes());
    }
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::Control;
    use crate::frame;

    fn profile(name: &str) -> Profile {
        Profile {
            name: name.to_owned(),
            about: "Building things that spin".to_owned(),
            avatar: None,
        }
    }

    #[test]
    fn nobody_else_can_change_a_name() {
        let maya = Identity::generate().unwrap();
        let time = Timestamp::from_millis(1000);
        let plate = Nameplate::new(&maya, profile("Maya"), time);
        assert!(plate.is_genuine());

        let later = Nameplate {
            time: Timestamp::from_millis(2000),
            ..plate.clone()
        };
        let other = Nameplate {
            profile: profile("Salim"),
            ..plate.clone()
        };
        let stolen = Nameplate {
            peer: Identity::generate().unwrap().peer(),
            ..plate.clone()
        };
        // What moves from one field to the other is another text.
        let mut shifted = plate.clone();
        shifted.profile.about.insert(0, 'a');
        shifted.profile.name.pop();
        for forged in [later, other, stolen, shifted] {
            assert!(!forged.is_genuine(), "{forged:?}");
        }
    }

    #[test]
    fn a_name_has_limits_no_matter_who_signs_it() {
        let identity = Identity::generate().unwrap();
        let time = Timestamp::from_millis(1);
        // One's own is trimmed.
        let own = Nameplate::new(&identity, profile("  Maya\n"), time);
        assert_eq!(own.profile.name, "Maya");
        assert!(own.is_genuine());
        for wild in ["", "a\u{7}b", &"c".repeat(500)] {
            let profile = profile(wild);
            let signature = identity.sign(&digest(identity.peer(), &profile, time));
            let plate = Nameplate {
                peer: identity.peer(),
                profile,
                time,
                signature,
            };
            assert!(!plate.is_genuine(), "{wild:?}");
        }
    }

    #[test]
    fn a_message_has_room_for_many_names() {
        let identity = Identity::generate().unwrap();
        let profile = Profile {
            name: "ن".repeat(crate::op::MAX_NAME),
            about: "ن".repeat(crate::control::MAX_ABOUT),
            avatar: None,
        };
        let plate = Nameplate::new(&identity, profile, Timestamp::from_millis(1));
        let message = Control::Names(vec![plate; MAX_NAMEPLATES]);
        let frame = frame::encode(&message);
        assert!(frame.len() < frame::MAX_FRAME / 4, "{}", frame.len());
        assert_eq!(frame::decode(&frame[4..]), Some(message));
    }
}
