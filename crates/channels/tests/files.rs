// Test values of the services' examples. cspell:ignore TUEFDRQ
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Voice messages, pictures and files of every chat app that gives them (ADR-0184): what each one sends,
//! as its documentation writes it, and where the bytes are then asked.

use bragnan_channels::testing::{FakeChats, OGG, PNG};
use bragnan_channels::{Attached, Channel, Inbound, Kind};
use bragnan_channels::{
    dingtalk, discord, google_chat, line, matrix, mattermost, rocket_chat, signal, slack, sms, telegram,
    viber, wecom, zalo, zulip,
};
use serde_json::{Value, json};

/// The words and the files of a message.
fn read(got: Option<Inbound>) -> (String, Vec<Attached>) {
    match got.expect("a message").kind {
        Kind::Files { text, files, .. } => (text, files),
        other => panic!("{other:?}"),
    }
}

fn one(got: Option<Inbound>) -> (String, Attached) {
    let (text, mut files) = read(got);
    assert_eq!(files.len(), 1);
    (text, files.remove(0))
}

fn update(message: Value) -> Option<Inbound> {
    let mut m = json!({ "message_id": 1, "chat": { "id": 42, "type": "private" }, "from": { "id": 42 } });
    m.as_object_mut()
        .unwrap()
        .extend(message.as_object().unwrap().clone());
    telegram::parse_update(&json!({ "update_id": 7, "message": m }), None)
}

#[test]
fn telegram_voice_photos_and_documents() {
    let (_, voice) = one(update(json!({
        "voice": { "file_id": "v1", "duration": 3, "mime_type": "audio/ogg", "file_size": 900 }
    })));
    assert!(voice.voice);
    assert_eq!((voice.id.as_str(), voice.size), ("v1", Some(900)));
    // The largest of its sizes, with its caption.
    let (text, photo) = one(update(json!({
        "caption": "what is it?",
        "photo": [{ "file_id": "small", "file_size": 10 }, { "file_id": "large", "file_size": 99 }]
    })));
    assert_eq!((text.as_str(), photo.id.as_str()), ("what is it?", "large"));
    let (_, plan) = one(update(json!({
        "document": { "file_id": "d1", "file_name": "plan.pdf", "mime_type": "application/pdf" }
    })));
    assert_eq!(plan.name.as_deref(), Some("plan.pdf"));
    assert!(!plan.voice);
    assert_eq!(
        update(json!({ "sticker": { "file_id": "s" } })).unwrap().kind,
        Kind::Other
    );
}

#[test]
fn discord_attachments_and_voice_messages() {
    let message = |flags: u32| {
        let d = json!({ "id": "1", "channel_id": "2", "author": { "id": "3", "username": "ada" }, "content": "",
            "flags": flags, "attachments": [{ "url": "https://cdn.discordapp.com/a/voice-message.ogg?ex=1",
                "filename": "voice-message.ogg", "content_type": "audio/ogg", "size": 12 }] });
        one(discord::parse_dispatch("MESSAGE_CREATE", &d, "99").map(|(i, _)| i)).1
    };
    assert!(message(8192).voice);
    assert!(!message(0).voice);
}

#[test]
fn slack_files_but_not_those_kept_elsewhere() {
    let v = json!({ "type": "events_api", "envelope_id": "e", "payload": { "event_id": "Ev1", "event": {
        "type": "message", "subtype": "file_share", "channel_type": "im", "channel": "D1", "user": "U1",
        "text": "read &lt;this&gt;", "files": [
            { "id": "F1", "name": "a.png", "mimetype": "image/png", "size": 5, "mode": "hosted",
              "url_private_download": "https://files.slack.com/files-pri/T-F1/download/a.png" },
            { "id": "F2", "name": "Doc", "is_external": true, "mode": "external",
              "url_private": "https://docs.google.com/x" }] } } });
    let (text, file) = one(slack::parse_envelope(&v, "BOT"));
    assert_eq!(text, "read <this>");
    assert_eq!(file.name.as_deref(), Some("a.png"));
}

#[test]
fn mattermost_rocket_chat_and_zulip() {
    let post = json!({ "id": "p1", "channel_id": "c1", "user_id": "u1", "message": "", "type": "",
        "file_ids": ["f1"], "metadata": { "files": [{ "id": "f1", "name": "a.pdf", "mime_type": "application/pdf",
        "size": 7 }] } });
    let event = json!({ "event": "posted", "data": { "channel_type": "D", "sender_name": "@ada", "post": post.to_string() } });
    let (_, file) = one(mattermost::parse_event(&event, &("bot".into(), "nova".into())));
    assert_eq!((file.id.as_str(), file.name.as_deref()), ("f1", Some("a.pdf")));

    let change = json!({ "msg": "changed", "collection": "stream-room-messages", "fields": { "args": [{
        "_id": "m1", "rid": "adabot", "u": { "_id": "ada", "username": "ada" }, "msg": "",
        "file": { "_id": "f1", "name": "a.png", "type": "image/png" },
        "files": [{ "_id": "f1" }, { "_id": "thumb" }] }] } });
    let (_, file) = one(rocket_chat::parse_change(&change, "bot", "nova"));
    assert_eq!(file.id, "f1");

    let message = |content: &str| {
        json!({ "type": "message", "message": { "id": 5, "type": "private", "sender_id": 9,
            "sender_full_name": "Ada", "display_recipient": [{}, {}], "content": content } })
    };
    let me = zulip::Me {
        id: 1,
        email: "nova@example.org".into(),
        name: "Nova".into(),
    };
    let two = "Look at [plan.pdf](/user_uploads/2/ab/plan.pdf) and ![](/user_uploads/2/cd/b.png) please";
    let (text, files) = read(zulip::parse_event(&message(two), &me));
    assert_eq!(text, "Look at  and  please");
    let ids: Vec<&str> = files.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["/user_uploads/2/ab/plan.pdf", "/user_uploads/2/cd/b.png"]);
    // A path that climbs is no file, and other links stay words.
    for words in ["[a](/user_uploads/../api/v1/users)", "see [a](https://a.example)"] {
        let got = zulip::parse_event(&message(words), &me).unwrap().kind;
        assert!(matches!(got, Kind::Text { text, .. } if text == words));
    }
}

#[test]
fn matrix_and_signal() {
    let room = |content: Value| {
        let event = json!({ "event_id": "$1", "sender": "@ada:example.org", "type": "m.room.message", "content": content });
        let data = json!({ "summary": { "m.joined_member_count": 2 }, "timeline": { "events": [event] } });
        one(matrix::parse_room("!r:example.org", &data, "@bot:example.org").pop())
    };
    let (text, file) = room(
        json!({ "msgtype": "m.image", "body": "a.png", "url": "mxc://example.org/abc",
        "info": { "mimetype": "image/png", "size": 9 } }),
    );
    assert_eq!((text.as_str(), file.name.as_deref()), ("", Some("a.png")));
    let (text, _) = room(
        json!({ "msgtype": "m.file", "body": "read this", "filename": "a.pdf",
        "url": "mxc://example.org/abc" }),
    );
    assert_eq!(text, "read this");
    let (_, voice) = room(
        json!({ "msgtype": "m.audio", "body": "Voice message", "url": "mxc://example.org/abc",
        "org.matrix.msc3245.voice": {} }),
    );
    assert!(voice.voice);

    let v = json!({ "account": "+1", "envelope": { "sourceUuid": "u-1", "timestamp": 5, "dataMessage": {
        "message": null, "attachments": [{ "contentType": "audio/aac", "filename": null, "id": "x.aac",
        "size": 40, "isVoiceNote": true }] } } });
    let (_, voice) = one(signal::parse(&v, "+1"));
    assert_eq!((voice.id.as_str(), voice.voice), ("x.aac", true));
}

#[test]
fn line_viber_zalo_and_text_messages() {
    let event = json!({ "events": [{ "type": "message", "webhookEventId": "w1", "source": { "type": "user", "userId": "U1" },
        "message": { "type": "audio", "id": "325708", "duration": 6000, "contentProvider": { "type": "line" } } }] });
    let (_, voice) = one(line::Line::parse(&event).pop());
    assert_eq!((voice.id.as_str(), voice.voice), ("325708", true));

    let sent = json!({ "event": "message", "message_token": 1, "sender": { "id": "v=", "name": "Ada" }, "message": {
        "type": "file", "media": "https://dl.example/a", "file_name": "a.pdf", "size": 10 } });
    let (_, file) = one(viber::Viber::parse(&sent));
    assert_eq!(file.name.as_deref(), Some("a.pdf"));

    let sent = json!({ "event_name": "message.image.received", "message": { "message_id": "m1", "caption": "this",
        "from": { "id": "u", "display_name": "Ada" }, "chat": { "id": "c", "chat_type": "PRIVATE" },
        "photo_url": "https://photo.example/a.jpg" } });
    let (text, _) = one(zalo::Zalo::parse(&sent));
    assert_eq!(text, "this");

    let fields = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    let (_, picture) = one(sms::Sms::parse(&fields(&[
        ("MessageSid", "MM1"),
        ("From", "+33612345678"),
        ("Body", ""),
        ("NumMedia", "1"),
        (
            "MediaUrl0",
            "https://api.twilio.com/2010-04-01/Accounts/AC/Messages/MM1/Media/ME1",
        ),
        ("MediaContentType0", "image/jpeg"),
    ])));
    assert_eq!(picture.mime.as_deref(), Some("image/jpeg"));
}

#[test]
fn google_chat_dingtalk_and_wecom() {
    let event = json!({ "type": "MESSAGE", "space": { "name": "spaces/A", "type": "DM" }, "user": { "displayName": "Ada" },
        "message": { "name": "spaces/A/messages/1", "attachment": [
            { "contentName": "a.pdf", "contentType": "application/pdf", "source": "UPLOADED_CONTENT",
              "attachmentDataRef": { "resourceName": "ClxTUEFDRQ==" } },
            { "contentName": "Doc", "source": "DRIVE_FILE", "driveDataRef": { "driveFileId": "1" } }] } });
    let (_, file) = one(google_chat::GoogleChat::parse(&event));
    assert_eq!(file.id, "ClxTUEFDRQ==");

    let frame = |data: Value| {
        json!({ "type": "CALLBACK", "headers": { "topic": "/v1.0/im/bot/messages/get", "messageId": "f" },
                "data": data.to_string() })
    };
    let said = |kind: &str, content: Value| {
        dingtalk::parse(&frame(
            json!({ "conversationType": "1", "senderStaffId": "staff1", "msgId": "m1",
                "senderNick": "Ada", "msgtype": kind, "content": content }),
        ))
    };
    let (_, picture) = one(said("picture", json!({ "downloadCode": "code1" })));
    assert_eq!(picture.id, "code1");
    // Its voice messages come written down.
    let voice = said(
        "audio",
        json!({ "downloadCode": "c", "recognition": "hello there" }),
    );
    assert!(matches!(voice.unwrap().kind, Kind::Text { text, .. } if text == "hello there"));

    let sent = json!({ "cmd": "aibot_msg_callback", "body": { "msgid": "m1", "chattype": "single",
        "from": { "userid": "ada" }, "msgtype": "file",
        "file": { "url": "https://ww-aibot.example/a", "aeskey": "k" } } });
    let (_, file) = one(wecom::parse(&sent));
    assert_eq!(file.id, "k https://ww-aibot.example/a");
}

#[tokio::test]
async fn the_bytes_come_from_where_each_app_keeps_them() {
    let chats = FakeChats::start().await;
    let clients = chats.clients();
    let file = |id: &str| Attached {
        id: id.into(),
        ..Attached::default()
    };
    for (channel, id, bytes) in [
        (Channel::TELEGRAM, "voice-1", OGG),
        (Channel::TELEGRAM, "photo-1", PNG),
        (Channel::WHATSAPP, "wa-photo-1", PNG),
        (Channel::ZULIP, "/user_uploads/2/ab/a.png", PNG),
    ] {
        let app = clients.get(channel).unwrap();
        let got = app.fetch("9", &file(id), 1000).await.unwrap();
        assert_eq!(got, bytes, "{}", channel.as_str());
        // Never more than what is asked.
        let e = app.fetch("9", &file(id), 3).await.unwrap_err();
        assert_eq!(e.kind, bragnan_core::error::ErrorKind::PayloadTooLarge);
    }
    // An app that only sends has nothing to give.
    for c in bragnan_channels::ALL {
        assert!(!c.about().files || c.about().two_way, "{}", c.as_str());
    }
}
