use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::http::handlers::server_settings::ServerSettings;

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub from: String,
}

impl SmtpConfig {
    #[must_use]
    pub fn from_settings(settings: &ServerSettings) -> Option<Self> {
        if !settings.smtp_enabled {
            return None;
        }
        let host = settings.smtp_host.trim().to_string();
        let from = settings.smtp_from.trim().to_string();
        if host.is_empty() || from.is_empty() {
            return None;
        }
        Some(Self {
            host,
            port: if settings.smtp_port == 0 {
                587
            } else {
                settings.smtp_port
            },
            username: settings.smtp_username.trim().to_string(),
            password: settings.smtp_password.clone(),
            from,
        })
    }
}

async fn read_response(reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> Result<(u16, String), String> {
    let mut full = String::new();
    let mut code = 0u16;
    loop {
        let mut line = String::new();
        let read = tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line))
            .await
            .map_err(|_| "SMTP server timed out.".to_string())?
            .map_err(|err| format!("SMTP read error: {err}"))?;
        if read == 0 {
            return Err("SMTP connection closed unexpectedly.".to_string());
        }
        if let Some(prefix) = line.get(..3)
            && let Ok(parsed) = prefix.parse::<u16>()
        {
            code = parsed;
        }
        full.push_str(&line);
        // Multi-line replies use '-' after the 3-digit code; final line uses ' ' or end.
        if line.as_bytes().get(3) != Some(&b'-') {
            break;
        }
    }
    Ok((code, full))
}

async fn send_cmd(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    command: &str,
    expected: &[u16],
) -> Result<String, String> {
    writer
        .write_all(command.as_bytes())
        .await
        .map_err(|err| format!("SMTP write error: {err}"))?;
    writer
        .write_all(b"\r\n")
        .await
        .map_err(|err| format!("SMTP write error: {err}"))?;
    writer.flush().await.map_err(|err| format!("SMTP flush error: {err}"))?;
    let (code, reply) = read_response(reader).await?;
    if !expected.contains(&code) {
        return Err(format!("SMTP returned unexpected status {code}: {}", reply.trim()));
    }
    Ok(reply)
}

fn sanitize_header(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_string()
}

fn dot_stuff(body: &str) -> String {
    let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len() + 16);
    for line in normalized.split('\n') {
        if line.starts_with('.') {
            out.push('.');
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out
}

/// Sends a plain-text email over an SMTP relay (`AUTH PLAIN` when credentials are configured).
///
/// # Errors
///
/// Returns a descriptive error string if connection, authentication, or delivery fails.
pub async fn send_email(config: &SmtpConfig, to: &str, subject: &str, body: &str) -> Result<(), String> {
    let recipient = sanitize_header(to);
    let from = sanitize_header(&config.from);
    if recipient.is_empty() || !recipient.contains('@') {
        return Err("Recipient email address is invalid.".to_string());
    }
    let addr = format!("{}:{}", config.host, config.port);
    let stream = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("Timed out connecting to SMTP server {addr}"))?
        .map_err(|err| format!("Failed to connect to SMTP server {addr}: {err}"))?;
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    let (greeting_code, greeting) = read_response(&mut reader).await?;
    if greeting_code != 220 {
        return Err(format!(
            "SMTP server rejected connection ({greeting_code}): {}",
            greeting.trim()
        ));
    }

    send_cmd(&mut write_half, &mut reader, "EHLO mion.local", &[250]).await?;

    if !config.username.is_empty() && !config.password.is_empty() {
        let auth_payload = format!("\0{}\0{}", config.username, config.password);
        let encoded = STANDARD.encode(auth_payload.as_bytes());
        send_cmd(&mut write_half, &mut reader, &format!("AUTH PLAIN {encoded}"), &[235]).await?;
    }

    send_cmd(&mut write_half, &mut reader, &format!("MAIL FROM:<{from}>"), &[250]).await?;
    send_cmd(
        &mut write_half,
        &mut reader,
        &format!("RCPT TO:<{recipient}>"),
        &[250, 251],
    )
    .await?;
    send_cmd(&mut write_half, &mut reader, "DATA", &[354]).await?;

    let safe_subject = sanitize_header(subject);
    let message = format!(
        "From: <{from}>\r\nTo: <{recipient}>\r\nSubject: {safe_subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}.\r\n",
        dot_stuff(body)
    );
    write_half
        .write_all(message.as_bytes())
        .await
        .map_err(|err| format!("SMTP write error: {err}"))?;
    write_half
        .flush()
        .await
        .map_err(|err| format!("SMTP flush error: {err}"))?;

    let (data_code, data_reply) = read_response(&mut reader).await?;
    if data_code != 250 {
        return Err(format!(
            "SMTP server rejected message ({data_code}): {}",
            data_reply.trim()
        ));
    }

    let _ = send_cmd(&mut write_half, &mut reader, "QUIT", &[221]).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_stuffing_escapes_leading_dots() {
        assert_eq!(dot_stuff("hello\n.world\nend"), "hello\r\n..world\r\nend\r\n");
    }

    #[test]
    fn header_sanitization_strips_crlf() {
        assert_eq!(sanitize_header("a@b.com\r\nBcc: x@y.com"), "a@b.com  Bcc: x@y.com");
    }
}
