use crate::models::{Statuses, UserProfile};
use crate::parser::selectors::{
    APP_DATA, AVATAR, BLOCKED_BADGE, ONLINE, REGISTRATION_DATE, REVIEWS, STATUS, USERNAME,
};
use crate::parser::{Error, Result};
use scraper::{ElementRef, Html};
use serde::Deserialize;

/// Application data embedded in the page's `data-app-data` attribute.
#[derive(Debug, Deserialize)]
pub(crate) struct AppData {
    /// ID of the authenticated user.
    #[serde(rename = "userId")]
    pub(crate) user_id: u32,
    /// CSRF token used for authenticated requests.
    #[serde(rename = "csrf-token")]
    pub(crate) csrf_token: String,
}

/// Parses a FunPay user profile from an HTML document.
///
/// # Errors
///
/// Returns [`Error::MissingElement`] if a required profile element is absent,
/// [`Error::MissingAttribute`] if a required attribute is absent,
/// [`Error::MissingText`] if a required text value is empty,
/// [`Error::FailedParseNumber`] if the review count is not a number, or
/// [`Error::InvalidAvatarStyle`] if the avatar URL cannot be extracted.
pub(crate) fn get_user(document: &Html) -> Result<UserProfile> {
    Ok(UserProfile {
        username: parse_username(document)?,
        registration_date: parse_registration_date(document)?,
        status: parse_status(document)?,
        reviews: parse_reviews(document)?,
        avatar_url: parse_avatar_url(document)?,
    })
}

/// Parses FunPay application data from the body's `data-app-data` attribute.
///
/// # Errors
///
/// Returns [`Error::MissingElement`] if the body element is absent,
/// [`Error::MissingAttribute`] if the attribute is missing, or
/// [`Error::FailedParseJson`] if the attribute is not valid JSON.
pub(crate) fn parse_app_data(document: &Html) -> Result<AppData> {
    let body = document
        .select(&APP_DATA)
        .next()
        .ok_or(Error::MissingElement("body"))?;

    let raw = body
        .attr("data-app-data")
        .ok_or(Error::MissingAttribute("data-app-data"))?;

    let app_data: AppData = serde_json::from_str(raw).map_err(Error::FailedParseJson)?;
    Ok(app_data)
}

/// Parses the user's display name from the profile header.
///
/// # Errors
///
/// Returns [`Error::MissingElement`] if the username element is absent.
fn parse_username(document: &Html) -> Result<String> {
    let username = document
        .select(&USERNAME)
        .next()
        .ok_or(Error::MissingElement("username"))?
        .text()
        .collect::<String>()
        .trim()
        .to_owned();

    Ok(username)
}

/// Parses the user's registration date without the relative age suffix.
///
/// # Errors
///
/// Returns [`Error::MissingElement`] if the date element is absent or
/// [`Error::MissingText`] if it contains no text.
fn parse_registration_date(document: &Html) -> Result<String> {
    let element = document
        .select(&REGISTRATION_DATE)
        .next()
        .ok_or(Error::MissingElement("registration date"))?;

    let date = element
        .text()
        .find(|text| !text.trim().is_empty())
        .ok_or(Error::MissingText("registration date"))?;

    Ok(normalize_whitespace(date))
}

/// Parses the user's account status from the profile header.
///
/// # Errors
///
/// Returns [`Error::MissingElement`] if the status element is absent or
/// [`Error::MissingText`] if the last seen text is empty.
fn parse_status(document: &Html) -> Result<Statuses> {
    if document.select(&BLOCKED_BADGE).next().is_some() {
        return Ok(Statuses::Blocked);
    }

    if document.select(&ONLINE).next().is_some() {
        return Ok(Statuses::Online);
    }

    let status = document
        .select(&STATUS)
        .next()
        .ok_or(Error::MissingElement("status"))?;
    let last_see = normalized_text(status);

    if last_see.is_empty() {
        return Err(Error::MissingText("status"));
    }

    Ok(Statuses::Offline { last_see })
}

/// Parses the number of reviews, defaulting to zero when the block is absent.
///
/// # Errors
///
/// Returns [`Error::MissingText`] if the reviews text is empty or
/// [`Error::FailedParseNumber`] if its first token is not a number.
fn parse_reviews(document: &Html) -> Result<u32> {
    let Some(element) = document.select(&REVIEWS).next() else {
        return Ok(0);
    };

    let text = normalized_text(element);
    let count = text
        .split_whitespace()
        .next()
        .ok_or(Error::MissingText("reviews"))?;

    count.parse::<u32>().map_err(Error::FailedParseNumber)
}

/// Extracts the avatar URL from the inline `background-image` style,
/// resolving root-relative paths against `https://funpay.com`.
///
/// # Errors
///
/// Returns [`Error::MissingElement`] if the avatar element is absent,
/// [`Error::MissingAttribute`] if it has no `style` attribute, or
/// [`Error::InvalidAvatarStyle`] if the style does not contain a URL.
fn parse_avatar_url(document: &Html) -> Result<String> {
    let element = document
        .select(&AVATAR)
        .next()
        .ok_or(Error::MissingElement("avatar"))?;

    let style = element
        .attr("style")
        .ok_or(Error::MissingAttribute("style"))?;

    let (_, rest) = style
        .split_once("url(")
        .ok_or_else(|| Error::InvalidAvatarStyle(style.to_owned()))?;
    let (url, _) = rest
        .split_once(')')
        .ok_or_else(|| Error::InvalidAvatarStyle(style.to_owned()))?;
    let url = url.trim().trim_matches(|ch| ch == '"' || ch == '\'');

    if url.is_empty() {
        return Err(Error::InvalidAvatarStyle(style.to_owned()));
    }

    let url = if url.starts_with('/') && !url.starts_with("//") {
        format!("https://funpay.com{url}")
    } else {
        url.to_owned()
    };

    Ok(url)
}

/// Collapses all whitespace in the element's text into single spaces.
fn normalized_text(element: ElementRef<'_>) -> String {
    normalize_whitespace(&element.text().collect::<String>())
}

/// Collapses all whitespace in `text` into single spaces.
fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONLINE_HTML: &str = include_str!("../../fixtures/user_online.html");
    const OFFLINE_HTML: &str = include_str!("../../fixtures/user_offline.html");
    const BLOCKED_HTML: &str = include_str!("../../fixtures/user_blocked.html");

    fn document(html: &str) -> Html {
        Html::parse_document(html)
    }

    #[test]
    fn parses_online_user() {
        let document = document(ONLINE_HTML);
        let user = get_user(&document).unwrap();

        assert_eq!(user.username, "TestUser");
        assert_eq!(user.registration_date, "1 January 2024, 12:00");
        assert!(matches!(&user.status, Statuses::Online));
        assert_eq!(user.reviews, 12);
        assert_eq!(user.avatar_url, "https://example.com/avatar.png");
    }

    #[test]
    fn parses_offline_user_without_reviews() {
        let document = document(OFFLINE_HTML);
        let user = get_user(&document).unwrap();

        assert_eq!(user.username, "OfflineUser");
        assert_eq!(user.registration_date, "2 February 2023, 09:30");
        match &user.status {
            Statuses::Offline { last_see } => {
                assert_eq!(last_see, "Seen 2 February 2024 at 09:30 (1 year ago)");
            }
            other => panic!("expected offline status, got {other:?}"),
        }
        assert_eq!(user.reviews, 0);
        assert_eq!(user.avatar_url, "https://funpay.com/img/layout/avatar.png");
    }

    #[test]
    fn parses_blocked_user() {
        let document = document(BLOCKED_HTML);
        let user = get_user(&document).unwrap();

        assert_eq!(user.username, "BlockedUser");
        assert_eq!(user.registration_date, "3 March 2022, 15:45");
        assert!(matches!(&user.status, Statuses::Blocked));
        assert_eq!(user.reviews, 33);
        assert_eq!(user.avatar_url, "https://example.com/blocked.png");
    }

    #[test]
    fn parses_app_data() {
        let document = document(ONLINE_HTML);
        let app_data = parse_app_data(&document).unwrap();

        assert_eq!(app_data.user_id, 12345);
        assert_eq!(app_data.csrf_token, "test-csrf-token");
    }

    #[test]
    fn rejects_missing_app_data_element() {
        let document = document("<!DOCTYPE html><html><body></body></html>");

        assert!(matches!(
            parse_app_data(&document),
            Err(Error::MissingElement("body"))
        ));
    }

    #[test]
    fn rejects_invalid_app_data_json() {
        let document =
            document(r#"<!DOCTYPE html><html><body data-app-data="{not json}"></body></html>"#);

        assert!(matches!(
            parse_app_data(&document),
            Err(Error::FailedParseJson(_))
        ));
    }

    #[test]
    fn rejects_missing_profile_element() {
        let document =
            document(r#"<!DOCTYPE html><html><body><div class="profile"></div></body></html>"#);

        assert!(matches!(
            get_user(&document),
            Err(Error::MissingElement("username"))
        ));
    }

    #[test]
    fn rejects_invalid_reviews_count() {
        let document = document(
            r#"<!DOCTYPE html>
            <html><body>
                <div class="profile">
                    <h1 class="online"><span class="mr4">User</span></h1>
                    <div class="profile-header-cols">
                        <div class="param-item">
                            <div class="text-nowrap">1 January 2024, 12:00<br>2 years ago</div>
                        </div>
                    </div>
                </div>
                <div class="profile-data-container">
                    <div class="offer">
                        <div class="text-mini text-light mb5">many reviews</div>
                    </div>
                </div>
            </body></html>"#,
        );

        assert!(matches!(
            get_user(&document),
            Err(Error::FailedParseNumber(_))
        ));
    }

    #[test]
    fn rejects_invalid_avatar_style() {
        let document = document(
            r#"<!DOCTYPE html>
            <html><body>
                <div class="profile">
                    <h1 class="online"><span class="mr4">User</span></h1>
                    <div class="profile-header-cols">
                        <div class="param-item">
                            <div class="text-nowrap">1 January 2024, 12:00<br>2 years ago</div>
                        </div>
                    </div>
                </div>
                <div class="profile-header">
                    <div class="avatar-photo" style="background-image: none;"></div>
                </div>
            </body></html>"#,
        );

        assert!(matches!(
            get_user(&document),
            Err(Error::InvalidAvatarStyle(_))
        ));
    }
}
