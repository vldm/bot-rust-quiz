use std::error::Error;
use teloxide::{
    prelude::*,
    types::{ChatPermissions, InlineKeyboardButton, InlineKeyboardMarkup, WebAppInfo},
    utils::command::BotCommands,
};
use bot_rust_quiz::quiz::store::SessionStore;

pub async fn run_bot(bot: Bot, session_store: SessionStore) -> Result<(), Box<dyn Error + Send + Sync>> {
    let handler = dptree::entry()
        .inspect(|_u: Update| {
            // Log all updates for debugging
            // log::info!("Update: {:?}", u);
        })
        .branch(Update::filter_chat_member().endpoint(chat_member_handler))
        .branch(
            Update::filter_message()
                .filter_command::<Command>()
                .endpoint(command_handler),
        );

    Dispatcher::builder(bot, handler)
        .dependencies(dptree::deps![session_store])
        .build()
        .dispatch()
        .await;

    Ok(())
}

#[derive(BotCommands, Clone)]
#[command(rename_rule = "lowercase")]
enum Command {
    Start(String), // Accept start parameter
}

async fn command_handler(bot: Bot, msg: Message, cmd: Command, store: SessionStore) -> ResponseResult<()> {
    match cmd {
        Command::Start(payload) => {
            // Parse the payload: format is "verify_SESSIONHASH"
            if let Some(session_hash) = payload.strip_prefix("verify_") {
                if !store.contains(session_hash) {
                    bot.send_message(
                        msg.chat.id,
                        "⚠️ This verification link is invalid or has expired. Please rejoin the group to request a new verification.",
                    )
                    .await?;
                    return Ok(());
                }

                // Send Web App button in private chat
                let base_url = std::env::var("WEB_APP_URL")
                    .unwrap_or_else(|_| "https://google.com".to_string());
                let web_app_url = format!("{}/?session={}", base_url, session_hash);

                let button = InlineKeyboardButton::web_app(
                    "🔐 Verify I'm Human",
                    WebAppInfo {
                        url: web_app_url.parse().unwrap(),
                    },
                );
                let keyboard = InlineKeyboardMarkup::new(vec![vec![button]]);

                bot.send_message(
                    msg.chat.id,
                    "Click the button below to complete the verification quiz:",
                )
                .reply_markup(keyboard)
                .await?;
            } else {
                bot.send_message(
                    msg.chat.id,
                    "👋 Welcome! I'm a verification bot for group chats.",
                )
                .await?;
            }
        }
    }
    Ok(())
}

async fn chat_member_handler(bot: Bot, chat_member: ChatMemberUpdated, store: SessionStore) -> ResponseResult<()> {
    // Check if the new state is "Member" and old state was "Left" or "Restricted" (joining)
    // Or simpler: if the new member is present in the update.

    log::debug!("Chat member updated: {:#?}", chat_member);
    // We strictly want to handle when a user JOINS.
    // old_chat_member.kind is Left/Kicked, new_chat_member.kind is Member/Restricted.

    let user_id = chat_member.old_chat_member.user.id;
    let chat_id = chat_member.chat.id;
    let user_id_raw = user_id.0;

    // Check if it's a join event (naive check: was not member, now is member)
    // Actually `ChatMemberUpdated` has `old_chat_member` and `new_chat_member`.

    // This is good metric for prod, but for debug purposes we want to re-send captcha to users who re-join the channel.
    let is_join = !chat_member.old_chat_member.is_present() && chat_member.new_chat_member.is_present();

    if is_join {
        log::info!("User {} joined chat {}", user_id, chat_id);

        // 1. Mute the user
        let permissions = ChatPermissions::empty(); // No permissions
        bot.restrict_chat_member(chat_id, user_id, permissions)
            .await?;

        // Generate a session hash and share it with the user for WebApp verification
        let session_hash = store.create_session(chat_id.0, user_id_raw);

        // 2. Send direct PM to user with verification link
        let me = bot.get_me().await?;
        let bot_username = me.username.as_ref().map(|s| s.as_str()).unwrap_or("your_bot");
        let deep_link = format!(
            "https://t.me/{}?start=verify_{}",
            bot_username,
            session_hash.clone()
        );

        // Create Web App button for private message
        let web_app_button = InlineKeyboardButton::web_app(
            "🔐 Verify I'm Human",
            WebAppInfo {
                url: format!("{}/?session={}", 
                    std::env::var("WEB_APP_URL").unwrap_or_else(|_| "https://google.com".to_string()),
                    session_hash
                ).parse().unwrap(),
            },
        );
        let web_app_keyboard = InlineKeyboardMarkup::new(vec![vec![web_app_button]]);

        // Try to send a private message to the user with Web App button
        let user_chat_id = ChatId(user_id.0 as i64);
        match bot
            .send_message(
                user_chat_id,
                "👋 Welcome! You've been temporarily muted in the group. Click the button below to verify you're human:",
            )
            .reply_markup(web_app_keyboard)
            .await
        {
            Ok(_) => {
                log::info!("Sent DM with Web App button to user {}", user_id);
            }
            Err(e) => {
                // If we can't DM the user, send a message in the group with deep link
                log::warn!("Failed to DM user {}, sending group message: {:?}", user_id, e);
                
                // Use deep link for group message (web_app doesn't work in groups)
                let fallback_button = InlineKeyboardButton::url(
                    "🔐 Verify I'm Human", 
                    deep_link.parse().unwrap(),
                );
                let fallback_keyboard = InlineKeyboardMarkup::new(vec![vec![fallback_button]]);
                
                let msg = bot.send_message(
                    chat_id,
                    format!(
                        "Welcome <a href=\"tg://user?id={}\">User</a>! Click the button to verify:",
                        user_id_raw
                    ),
                )
                .parse_mode(teloxide::types::ParseMode::Html)
                .reply_markup(fallback_keyboard)
                .await?;

                // Delete the message after 60 seconds to keep chat clean
                let bot_clone = bot.clone();
                let chat_id_clone = chat_id;
                let message_id = msg.id;
                tokio::spawn(async move {
                    tokio::time::sleep(tokio::time::Duration::from_secs(60)).await;
                    let _ = bot_clone.delete_message(chat_id_clone, message_id).await;
                });
            }
        }
    }

    Ok(())
}


