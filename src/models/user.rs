use serde::Serialize;

/// Authenticated FunPay user.
#[derive(Debug, Serialize)]
pub struct CurrentUser {
    /// Unique FunPay user ID.
    id: u32,
    /// Profile details of the user.
    profile: UserProfile,
}

/// Public FunPay user profile.
#[derive(Debug, Serialize)]
pub struct UserProfile {
    /// Display username.
    pub username: String,
    /// Registration date as displayed on FunPay, e.g.
    /// `24 March 2024, 18:55`.
    pub registration_date: String,
    /// Current account status.
    pub status: Statuses,
    /// Number of reviews left for the user.
    pub reviews: u32,
    /// Absolute URL of the user's avatar.
    pub avatar_url: String,
}

/// Current account status of a FunPay user.
#[derive(Debug, Serialize)]
pub enum Statuses {
    /// User is online.
    Online,
    /// User is offline.
    Offline {
        /// Last seen text as displayed on FunPay, e.g.
        /// `Seen 4 November at 23:21 (2 months ago)`.
        last_see: String,
    },
    /// User is blocked.
    Blocked,
}
