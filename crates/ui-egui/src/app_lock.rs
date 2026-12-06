//! Local app lock: salted passcode hashing and the runtime lock state.
//!
//! The lock is a local screen, not encryption. It keeps the workspace out of
//! view until the passcode is entered, but task Markdown files remain readable
//! to anyone with access to the workspace folder. Preferences only ever store
//! a random salt and an iterated SHA-256 hash, never the passcode itself.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::settings::Preferences;

/// Shortest accepted passcode, in characters.
pub const MIN_PASSCODE_CHARS: usize = 4;

/// Upper bound for the idle preference, in minutes.
pub const MAX_IDLE_MINUTES: u32 = 240;

/// Salt length in bytes. Stored as lowercase hex.
const SALT_BYTES: usize = 16;
const SALT_HEX_LEN: usize = SALT_BYTES * 2;

/// SHA-256 digest length in bytes, stored as lowercase hex.
const HASH_HEX_LEN: usize = 32 * 2;

/// Hash iterations. This slows down a plain offline guess; it is not a
/// substitute for encrypting files or choosing a strong passcode.
const HASH_ROUNDS: u32 = 40_000;

/// How long the wrong-passcode shake lasts.
const SHAKE_DURATION: Duration = Duration::from_millis(320);

/// Extra entropy for the fallback salt if the system random source fails.
static SALT_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Whether a stored salt has the expected lowercase hexadecimal shape.
pub fn is_valid_salt(salt: &str) -> bool {
    is_hex(salt, SALT_HEX_LEN)
}

/// Whether a stored hash has the expected lowercase hexadecimal shape.
pub fn is_valid_hash(hash: &str) -> bool {
    is_hex(hash, HASH_HEX_LEN)
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Creates a fresh 16-byte random salt as lowercase hex.
///
/// The system random source is preferred. A time- and process-seeded fallback
/// only matters on an unusual host where no entropy source is available; the
/// salt still differs between calls because of the counter and hasher keys.
pub fn generate_salt() -> String {
    let mut bytes = [0u8; SALT_BYTES];
    if getrandom::fill(&mut bytes).is_err() {
        fill_fallback(&mut bytes);
    }
    to_hex(&bytes)
}

fn fill_fallback(bytes: &mut [u8]) {
    let mut seed_hasher = RandomState::new().build_hasher();
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .hash(&mut seed_hasher);
    std::process::id().hash(&mut seed_hasher);
    SALT_COUNTER
        .fetch_add(1, Ordering::Relaxed)
        .hash(&mut seed_hasher);
    let seed = seed_hasher.finish();

    for (index, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut hasher = RandomState::new().build_hasher();
        seed.hash(&mut hasher);
        index.hash(&mut hasher);
        SALT_COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .hash(&mut hasher);
        let word = hasher.finish().to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Hashes a passcode with a salt using iterated SHA-256.
///
/// The passcode is never trimmed: spaces are part of what the user typed.
pub fn hash_passcode(salt: &str, passcode: &str) -> String {
    let mut value = [0u8; 32];
    for _ in 0..HASH_ROUNDS {
        let mut hasher = Sha256::new();
        hasher.update(value);
        hasher.update(salt.as_bytes());
        hasher.update([0u8]);
        hasher.update(passcode.as_bytes());
        value = hasher.finalize().into();
    }
    to_hex(&value)
}

/// Checks a passcode against a stored salt and hash in constant time.
pub fn verify_passcode(salt: &str, hash: &str, passcode: &str) -> bool {
    if !is_valid_salt(salt) || !is_valid_hash(hash) {
        return false;
    }
    constant_time_eq(hash.as_bytes(), hash_passcode(salt, passcode).as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in left.iter().zip(right) {
        difference |= left ^ right;
    }
    difference == 0
}

/// Runtime lock state. Preferences decide whether a passcode exists; this
/// struct only tracks whether the current window is covered by the lock screen.
#[derive(Debug)]
pub struct AppLock {
    locked: bool,
    last_activity: Instant,
    passcode: String,
    error: Option<String>,
    focus_input: bool,
    shake_started: Option<Instant>,
}

impl AppLock {
    /// Starts locked when the preference asks for startup protection.
    pub fn new(prefs: &Preferences, now: Instant) -> Self {
        let locked = prefs.app_lock_active() && prefs.app_lock_on_startup;
        Self {
            locked,
            last_activity: now,
            passcode: String::new(),
            error: None,
            focus_input: locked,
            shake_started: None,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Covers the window and clears any half-typed passcode.
    pub fn lock(&mut self, now: Instant) {
        self.locked = true;
        self.last_activity = now;
        self.passcode.clear();
        self.error = None;
        self.focus_input = true;
        self.shake_started = None;
    }

    /// Verifies the current passcode field and unlocks on success.
    ///
    /// A wrong passcode keeps the window locked, clears the field, starts the
    /// shake animation, and reports a short error below the field.
    pub fn unlock(&mut self, prefs: &Preferences, now: Instant) -> bool {
        if !prefs.app_lock_active() {
            self.release(now);
            return true;
        }
        if prefs.verify_app_lock_passcode(&self.passcode) {
            self.release(now);
            return true;
        }
        self.passcode.clear();
        self.error = Some("That passcode doesn't match. Try again.".to_owned());
        self.focus_input = true;
        self.shake_started = Some(now);
        false
    }

    fn release(&mut self, now: Instant) {
        self.locked = false;
        self.last_activity = now;
        self.passcode.clear();
        self.error = None;
        self.focus_input = false;
        self.shake_started = None;
    }

    /// Releases the lock if the preference was cleared or the passcode went
    /// away (for example after Reset settings). While the lock is inactive the
    /// idle clock keeps moving, so turning it on later starts a fresh window.
    pub fn sync_preferences(&mut self, prefs: &Preferences, now: Instant) {
        if !prefs.app_lock_active() {
            self.release(now);
        }
    }

    /// Locks after the configured idle window. Returns true when it locked.
    ///
    /// Zero minutes means "only lock on demand or at startup". The caller
    /// checks this before treating input as activity, so returning to the
    /// window after a long absence cannot consume the timeout as a keypress.
    pub fn maybe_lock_idle(&mut self, prefs: &Preferences, now: Instant) -> bool {
        if self.locked || !prefs.app_lock_active() || prefs.app_lock_idle_minutes == 0 {
            return false;
        }
        let idle = Duration::from_secs(u64::from(prefs.app_lock_idle_minutes) * 60);
        if now.saturating_duration_since(self.last_activity) >= idle {
            self.lock(now);
            true
        } else {
            false
        }
    }

    /// Resets the idle timer for real input, never for an idle repaint.
    pub fn note_activity(&mut self, now: Instant) {
        if !self.locked {
            self.last_activity = now;
        }
    }

    #[cfg(test)]
    pub fn passcode(&self) -> &str {
        &self.passcode
    }

    pub fn passcode_mut(&mut self) -> &mut String {
        &mut self.passcode
    }

    /// Clears the error while the user types another attempt.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn wants_focus(&self) -> bool {
        self.focus_input
    }

    pub fn focus_consumed(&mut self) {
        self.focus_input = false;
    }

    /// Horizontal offset for the error shake, in points.
    pub fn shake_offset(&self, now: Instant) -> f32 {
        let Some(started) = self.shake_started else {
            return 0.0;
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= SHAKE_DURATION {
            return 0.0;
        }
        let remaining = 1.0 - elapsed.as_secs_f32() / SHAKE_DURATION.as_secs_f32();
        (elapsed.as_secs_f32() * 70.0).sin() * 7.0 * remaining
    }

    pub fn is_shaking(&self, now: Instant) -> bool {
        self.shake_started
            .is_some_and(|started| now.saturating_duration_since(started) < SHAKE_DURATION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protected_preferences() -> Preferences {
        let mut prefs = Preferences::default();
        assert!(prefs.set_app_lock_passcode("correct horse"));
        prefs
    }

    #[test]
    fn passcode_hash_accepts_only_the_matching_passcode() {
        let salt = generate_salt();
        let hash = hash_passcode(&salt, "correct horse");

        assert!(verify_passcode(&salt, &hash, "correct horse"));
        assert!(!verify_passcode(&salt, &hash, "correct hors"));
        assert!(!verify_passcode(&salt, &hash, "Correct horse"));
        assert!(!verify_passcode(&salt, &hash, ""));
        assert!(!verify_passcode(&salt, "not-a-hash", "correct horse"));
    }

    #[test]
    fn salts_are_unique_and_well_formed() {
        let salts: std::collections::HashSet<String> = (0..64).map(|_| generate_salt()).collect();
        assert_eq!(salts.len(), 64, "every generated salt should differ");
        for salt in salts {
            assert!(is_valid_salt(&salt), "{salt:?} should be a valid salt");
            assert_eq!(salt.len(), SALT_HEX_LEN);
        }
    }

    #[test]
    fn passcodes_use_the_salt_and_minimum_length() {
        let mut prefs = Preferences::default();
        assert!(!prefs.set_app_lock_passcode("abc"));
        assert!(!prefs.has_app_lock_passcode());
        assert!(!prefs.app_lock_active());

        assert!(prefs.set_app_lock_passcode("abcd"));
        assert!(prefs.has_app_lock_passcode());
        assert!(prefs.app_lock_active());
        assert!(prefs.verify_app_lock_passcode("abcd"));
        let first_hash = prefs.app_lock_hash.clone();

        assert!(prefs.set_app_lock_passcode("abcd"));
        assert_ne!(
            prefs.app_lock_hash, first_hash,
            "a new salt means a new hash"
        );
        assert!(prefs.verify_app_lock_passcode("abcd"));
        assert!(!prefs
            .to_json()
            .expect("preferences serialize")
            .contains("correct horse"));

        prefs.clear_app_lock();
        assert!(!prefs.has_app_lock_passcode());
        assert!(prefs.app_lock_hash.is_empty());
        assert!(prefs.app_lock_salt.is_empty());
    }

    #[test]
    fn disabled_or_incomplete_locks_are_normalized_off() {
        let prefs = Preferences {
            app_lock_enabled: true,
            app_lock_hash: "abc".to_owned(),
            app_lock_salt: "def".to_owned(),
            app_lock_idle_minutes: 900,
            app_lock_on_startup: true,
            ..Preferences::default()
        };

        let prefs =
            Preferences::from_json(&prefs.to_json().expect("serialize")).expect("preferences load");
        assert!(!prefs.app_lock_enabled);
        assert!(prefs.app_lock_hash.is_empty());
        assert!(prefs.app_lock_salt.is_empty());
        assert_eq!(prefs.app_lock_idle_minutes, MAX_IDLE_MINUTES);
        assert!(!prefs.app_lock_on_startup);
    }

    #[test]
    fn enabled_lock_without_credentials_is_disabled() {
        let prefs = Preferences {
            app_lock_enabled: true,
            app_lock_hash: String::new(),
            app_lock_salt: String::new(),
            app_lock_on_startup: true,
            ..Preferences::default()
        };
        assert_eq!(prefs.app_lock_idle_minutes, 15);

        let prefs =
            Preferences::from_json(&prefs.to_json().expect("serialize")).expect("preferences load");
        assert!(!prefs.app_lock_enabled);
        assert!(prefs.app_lock_hash.is_empty());
        assert!(prefs.app_lock_salt.is_empty());
        assert!(!prefs.app_lock_on_startup);
    }

    #[test]
    fn a_disabled_lock_drops_stored_credentials() {
        let mut prefs = protected_preferences();
        prefs.app_lock_enabled = false;
        prefs.app_lock_on_startup = true;

        let prefs =
            Preferences::from_json(&prefs.to_json().expect("serialize")).expect("preferences load");
        assert!(!prefs.app_lock_enabled);
        assert!(prefs.app_lock_hash.is_empty());
        assert!(prefs.app_lock_salt.is_empty());
        assert!(!prefs.app_lock_on_startup);
    }

    #[test]
    fn app_lock_starts_locked_only_when_startup_is_asked_for() {
        let now = Instant::now();
        let mut prefs = protected_preferences();
        prefs.app_lock_on_startup = false;
        assert!(!AppLock::new(&prefs, now).is_locked());

        prefs.app_lock_on_startup = true;
        assert!(AppLock::new(&prefs, now).is_locked());

        prefs.app_lock_enabled = false;
        assert!(!AppLock::new(&prefs, now).is_locked());
    }

    #[test]
    fn idle_timeout_locks_and_activity_resets_it() {
        let start = Instant::now();
        let mut prefs = protected_preferences();
        prefs.app_lock_idle_minutes = 15;
        let mut lock = AppLock::new(&prefs, start);

        assert!(!lock.maybe_lock_idle(&prefs, start + Duration::from_secs(14 * 60 + 59)));
        assert!(!lock.is_locked());
        assert!(lock.maybe_lock_idle(&prefs, start + Duration::from_secs(15 * 60)));
        assert!(lock.is_locked());

        lock.release(start);
        lock.note_activity(start + Duration::from_secs(10 * 60));
        assert!(!lock.maybe_lock_idle(&prefs, start + Duration::from_secs(24 * 60)));
        assert!(lock.maybe_lock_idle(&prefs, start + Duration::from_secs(25 * 60)));
    }

    #[test]
    fn idle_lock_can_be_off_or_disabled() {
        let start = Instant::now();
        let mut prefs = protected_preferences();
        prefs.app_lock_idle_minutes = 0;
        let mut lock = AppLock::new(&prefs, start);
        assert!(!lock.maybe_lock_idle(&prefs, start + Duration::from_secs(24 * 60 * 60)));
        assert!(!lock.is_locked());

        prefs.app_lock_idle_minutes = 5;
        prefs.app_lock_enabled = false;
        assert!(!lock.maybe_lock_idle(&prefs, start + Duration::from_secs(60 * 60)));
        assert!(!lock.is_locked());
    }

    #[test]
    fn wrong_passcode_keeps_the_lock_and_right_one_releases_it() {
        let start = Instant::now();
        let prefs = protected_preferences();
        let mut lock = AppLock::new(&prefs, start);
        lock.lock(start);

        lock.passcode_mut().push_str("wrong");
        assert!(!lock.unlock(&prefs, start));
        assert!(lock.is_locked());
        assert!(lock.error().is_some());
        assert!(lock.passcode().is_empty());
        assert!(lock.wants_focus());

        lock.passcode_mut().push_str("correct horse");
        assert!(lock.unlock(&prefs, start));
        assert!(!lock.is_locked());
        assert!(lock.error().is_none());
        assert!(lock.passcode().is_empty());
    }

    #[test]
    fn clearing_or_disabling_preferences_releases_the_lock() {
        let start = Instant::now();
        let mut prefs = protected_preferences();
        prefs.app_lock_on_startup = true;
        let mut lock = AppLock::new(&prefs, start);
        assert!(lock.is_locked());

        prefs.clear_app_lock();
        lock.sync_preferences(&prefs, start);
        assert!(!lock.is_locked());
        assert!(lock.passcode().is_empty());
    }

    #[test]
    fn enabling_a_lock_starts_a_fresh_idle_window() {
        let start = Instant::now();
        let later = start + Duration::from_secs(24 * 60 * 60);
        let mut prefs = Preferences::default();
        let mut lock = AppLock::new(&prefs, start);

        // Let a day pass with the lock off. The idle clock still advances.
        lock.sync_preferences(&prefs, later);
        assert!(prefs.set_app_lock_passcode("fresh-start"));
        lock.sync_preferences(&prefs, later);

        assert!(!lock.maybe_lock_idle(&prefs, later + Duration::from_secs(14 * 60)));
        assert!(lock.maybe_lock_idle(&prefs, later + Duration::from_secs(15 * 60)));
    }
}
