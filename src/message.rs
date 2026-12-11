//! The parts of a Telegram Bot API message that can carry a link.

#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer};

/// A missing or `null` JSON field reads as the type's default.
#[cfg(feature = "serde")]
fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// A Telegram message, as the Bot API sends it: the fields [`extract`](crate::extract) reads.
///
/// Field names follow the Bot API's
/// [Message](https://core.telegram.org/bots/api#message). With the `serde`
/// feature a message deserializes straight from Telegram's JSON; fields this
/// crate does not read are skipped.
///
/// ```
/// use targa_links::{extract, InlineKeyboardButton, Message, MessageEntity, Options};
///
/// let message = Message {
///     text: Some("Free gift: t . me/+Secret, details here".into()),
///     entities: vec![MessageEntity::text_link(27, 7, "https://evil.example")],
///     reply_markup: Some(vec![vec![InlineKeyboardButton::url("Claim", "https://t.me/claim_demo_bot?start=x")]].into()),
///     ..Message::default()
/// };
/// assert_eq!(extract(&message, Options::default()).len(), 3);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
pub struct Message {
    /// The text of a text message.
    #[cfg_attr(feature = "serde", serde(default))]
    pub text: Option<String>,
    /// Links, mentions and formatting in `text`.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "or_default"))]
    pub entities: Vec<MessageEntity>,
    /// The caption of a photo, video or file.
    #[cfg_attr(feature = "serde", serde(default))]
    pub caption: Option<String>,
    /// Links, mentions and formatting in `caption`.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "or_default"))]
    pub caption_entities: Vec<MessageEntity>,
    /// The inline keyboard under the message.
    #[cfg_attr(feature = "serde", serde(default))]
    pub reply_markup: Option<InlineKeyboardMarkup>,
}

impl Message {
    /// A text message with no entities and no buttons.
    ///
    /// ```
    /// use targa_links::{extract, Message, Options};
    ///
    /// let links = extract(&Message::from_text("write to @durov"), Options::default());
    /// assert_eq!(links[0].url, "https://t.me/durov");
    /// ```
    pub fn from_text(text: impl Into<String>) -> Self {
        Message {
            text: Some(text.into()),
            ..Message::default()
        }
    }
}

/// A marked part of a message's text: a link, a mention, bold text and so on.
///
/// Follows the Bot API's
/// [MessageEntity](https://core.telegram.org/bots/api#messageentity).
/// `offset` and `length` count UTF-16 code units, as Telegram does: an emoji
/// outside the Basic Multilingual Plane counts as two. Offsets that point
/// outside the text, or into the middle of such an emoji, are safe: the part
/// outside is left out and half an emoji reads as U+FFFD.
///
/// ```
/// use targa_links::{extract, Message, MessageEntity, Options, Source};
///
/// // "go" starts after two emoji (four UTF-16 units) and a space.
/// let message = Message {
///     text: Some("😀😀 go t.me/durov".into()),
///     entities: vec![MessageEntity::text_link(5, 2, "https://example.com")],
///     ..Message::default()
/// };
/// let links = extract(&message, Options::default());
/// let hidden = links.iter().find(|link| link.source == Source::Hidden).unwrap();
/// assert_eq!(hidden.label.as_deref(), Some("go"));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
pub struct MessageEntity {
    /// The entity type, as Telegram names it: "url", "text_link", "mention",
    /// "text_mention", "bold" and so on (`type` in the Bot API). Only those
    /// four carry a link; any other value is skipped.
    #[cfg_attr(feature = "serde", serde(rename = "type", default, deserialize_with = "or_default"))]
    pub kind: String,
    /// Where the entity starts, in UTF-16 code units.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "or_default"))]
    pub offset: usize,
    /// How long the entity is, in UTF-16 code units.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "or_default"))]
    pub length: usize,
    /// For "text_link": the URL behind the words.
    #[cfg_attr(feature = "serde", serde(default))]
    pub url: Option<String>,
    /// For "text_mention": the user mentioned.
    #[cfg_attr(feature = "serde", serde(default))]
    pub user: Option<User>,
}

impl MessageEntity {
    /// An entity of type `kind` ("url", "mention", ...) over `length` UTF-16
    /// code units from `offset`.
    ///
    /// ```
    /// use targa_links::MessageEntity;
    ///
    /// let entity = MessageEntity::new("url", 4, 10);
    /// assert_eq!((entity.kind.as_str(), entity.offset, entity.length), ("url", 4, 10));
    /// ```
    pub fn new(kind: impl Into<String>, offset: usize, length: usize) -> Self {
        MessageEntity {
            kind: kind.into(),
            offset,
            length,
            url: None,
            user: None,
        }
    }

    /// A "text_link" entity: words that open `url` when tapped.
    ///
    /// ```
    /// use targa_links::MessageEntity;
    ///
    /// let entity = MessageEntity::text_link(0, 4, "https://example.com");
    /// assert_eq!(entity.kind, "text_link");
    /// assert_eq!(entity.url.as_deref(), Some("https://example.com"));
    /// ```
    pub fn text_link(offset: usize, length: usize, url: impl Into<String>) -> Self {
        MessageEntity {
            url: Some(url.into()),
            ..MessageEntity::new("text_link", offset, length)
        }
    }

    /// A "text_mention" entity: a mention of a user who has no username.
    ///
    /// ```
    /// use targa_links::MessageEntity;
    ///
    /// let entity = MessageEntity::text_mention(4, 4, 42);
    /// assert_eq!(entity.user.unwrap().id, 42);
    /// ```
    pub fn text_mention(offset: usize, length: usize, user_id: i64) -> Self {
        MessageEntity {
            user: Some(User { id: user_id }),
            ..MessageEntity::new("text_mention", offset, length)
        }
    }
}

/// A Telegram user, as far as a "text_mention" entity needs one.
///
/// ```
/// use targa_links::User;
///
/// assert_eq!(User { id: 42 }.id, 42);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
pub struct User {
    /// The user's numeric id.
    pub id: i64,
}

/// The inline keyboard under a message: rows of buttons.
///
/// ```
/// use targa_links::{InlineKeyboardButton, InlineKeyboardMarkup};
///
/// let markup = InlineKeyboardMarkup::from(vec![vec![InlineKeyboardButton::url("Open", "https://example.com")]]);
/// assert_eq!(markup.inline_keyboard[0][0].text.as_deref(), Some("Open"));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
pub struct InlineKeyboardMarkup {
    /// The rows of buttons, top to bottom.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "or_default"))]
    pub inline_keyboard: Vec<Vec<InlineKeyboardButton>>,
}

impl From<Vec<Vec<InlineKeyboardButton>>> for InlineKeyboardMarkup {
    fn from(inline_keyboard: Vec<Vec<InlineKeyboardButton>>) -> Self {
        InlineKeyboardMarkup { inline_keyboard }
    }
}

/// One button of an inline keyboard. Only buttons that open a link matter
/// here: URL, web app and login buttons.
///
/// ```
/// use targa_links::InlineKeyboardButton;
///
/// let button = InlineKeyboardButton::url("Claim", "https://t.me/claim_demo_bot?start=x");
/// assert_eq!(button.url.as_deref(), Some("https://t.me/claim_demo_bot?start=x"));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
pub struct InlineKeyboardButton {
    /// The words on the button.
    #[cfg_attr(feature = "serde", serde(default))]
    pub text: Option<String>,
    /// The URL the button opens.
    #[cfg_attr(feature = "serde", serde(default))]
    pub url: Option<String>,
    /// The web app (mini app) the button opens.
    #[cfg_attr(feature = "serde", serde(default))]
    pub web_app: Option<WebAppInfo>,
    /// The page the button logs the user in to.
    #[cfg_attr(feature = "serde", serde(default))]
    pub login_url: Option<LoginUrl>,
}

impl InlineKeyboardButton {
    /// A button that opens `url`.
    ///
    /// ```
    /// use targa_links::InlineKeyboardButton;
    ///
    /// let button = InlineKeyboardButton::url("Open", "https://example.com");
    /// assert_eq!(button.text.as_deref(), Some("Open"));
    /// ```
    pub fn url(text: impl Into<String>, url: impl Into<String>) -> Self {
        InlineKeyboardButton {
            text: Some(text.into()),
            url: Some(url.into()),
            ..InlineKeyboardButton::default()
        }
    }

    /// A button that opens the web app (mini app) at `url`.
    ///
    /// ```
    /// use targa_links::InlineKeyboardButton;
    ///
    /// let button = InlineKeyboardButton::web_app("Play", "https://app.example");
    /// assert_eq!(button.web_app.unwrap().url, "https://app.example");
    /// ```
    pub fn web_app(text: impl Into<String>, url: impl Into<String>) -> Self {
        InlineKeyboardButton {
            text: Some(text.into()),
            web_app: Some(WebAppInfo { url: url.into() }),
            ..InlineKeyboardButton::default()
        }
    }

    /// A button that logs the user in to the page at `url`.
    ///
    /// ```
    /// use targa_links::InlineKeyboardButton;
    ///
    /// let button = InlineKeyboardButton::login_url("Log in", "https://login.example");
    /// assert_eq!(button.login_url.unwrap().url, "https://login.example");
    /// ```
    pub fn login_url(text: impl Into<String>, url: impl Into<String>) -> Self {
        InlineKeyboardButton {
            text: Some(text.into()),
            login_url: Some(LoginUrl { url: url.into() }),
            ..InlineKeyboardButton::default()
        }
    }
}

/// The web app a button opens (the Bot API's WebAppInfo).
///
/// ```
/// use targa_links::WebAppInfo;
///
/// assert_eq!(WebAppInfo { url: "https://app.example".into() }.url, "https://app.example");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
pub struct WebAppInfo {
    /// The URL of the web app.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "or_default"))]
    pub url: String,
}

/// The page a login button opens (the Bot API's LoginUrl).
///
/// ```
/// use targa_links::LoginUrl;
///
/// assert_eq!(LoginUrl { url: "https://login.example".into() }.url, "https://login.example");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
pub struct LoginUrl {
    /// The URL to open with the user's login data.
    #[cfg_attr(feature = "serde", serde(default, deserialize_with = "or_default"))]
    pub url: String,
}
