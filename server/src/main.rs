mod panel;
#[path = "../../shared/panel_http.rs"]
mod panel_http;
#[path = "../../src/password.rs"]
mod password;
mod panel_core {
    include!("../../shared/password_inputs.rs");
    include!("../../shared/panel_origin.rs");
    include!("../../shared/panel_assets.rs");
}

#[path = "../../shared/alarm_command.rs"]
mod alarm_command;
mod cascade;
mod commands;
mod directory;
mod discovery;
#[path = "../../shared/home_voice.rs"]
mod home_voice;
mod members;
mod protocol;
mod timers;

use std::{env, path::Path};

use directory::Directory;
use goodwin_error::{Result, bail};

const USAGE: &str = "Usage: goodwin-server <command> <private-data-dir> [arguments]
  init       <dir>
  home       <dir> <name>
  homes      <dir>
  add-user   <dir>
  grant-home <dir> <user-id> <home-id>
  revoke-home <dir> <user-id> <home-id>
  authorize-phone <dir> <user-id> <phone-name>
  phones     <dir> <user-id>
  revoke-phone <dir> <phone-id>
  room       <dir> <home-id> <name>
  rooms      <dir> <home-id>
  discover
  invite     <dir> <home-id> <room-id> <station-name>
  invite     <dir> <home-id> <room-id> --speaker <discovery-id>
  move       <dir> <home-id> <device-id> <room-id>
  revoke     <dir> <home-id> <device-id>
  devices    <dir> <home-id>
  play-alarm <dir> <home-id> <device-id> <operation-id> <ttl-seconds>
  command    <dir> <home-id> <command-id>
  presence   <dir> <home-id> <user-id> <device-id>
  serve      <dir> <address:port> <certificate-chain.pem> <private-key.pem> [--voice-worker <program> [args...]]";

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.as_slice() == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    if args.as_slice() == ["discover"] {
        println!("{}", serde_json::to_string_pretty(&discovery::browse()?)?);
        return Ok(());
    }
    let [command, dir, rest @ ..] = args.as_slice() else {
        bail!("{USAGE}")
    };
    let directory = Directory::new(Path::new(dir));
    if command != "init" {
        directory.upgrade()?;
    }
    match (command.as_str(), rest) {
        ("init", []) => directory.initialize()?,
        ("home", [name]) => println!("{}", directory.add_home(name)?),
        ("homes", []) => println!("{}", serde_json::to_string_pretty(&directory.homes()?)?),
        ("add-user", []) => {
            let password = if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                rpassword::prompt_password("New user password: ")?
            } else {
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                line.trim_end_matches(['\r', '\n']).to_owned()
            };
            println!("{}", directory.add_user(&password)?);
        }
        ("grant-home", [user, home]) => directory.grant_home(user.parse()?, home)?,
        ("revoke-home", [user, home]) => directory.revoke_home(user.parse()?, home)?,
        ("authorize-phone", [user, name]) => {
            println!("{}", directory.authorize_phone(user.parse()?, name)?)
        }
        ("phones", [user]) => println!(
            "{}",
            serde_json::to_string_pretty(&directory.phones(user.parse()?)?)?
        ),
        ("revoke-phone", [phone]) => directory.revoke_phone(phone.parse()?)?,
        ("room", [home, name]) => println!("{}", directory.add_room(home, name)?),
        ("rooms", [home]) => println!("{}", serde_json::to_string_pretty(&directory.rooms(home)?)?),
        ("invite", [home, room, station]) => println!("{}", directory.invite(home, room, station)?),
        ("invite", [home, room, flag, id]) if flag == "--speaker" => {
            let speaker = discovery::browse()?
                .into_iter()
                .find(|speaker| speaker.id == *id);
            let Some(speaker) = speaker else {
                bail!("Speaker not found on the local network")
            };
            let invitation =
                directory.invite_with_panel(home, room, &speaker.name, Some(&speaker.panel_url))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "speaker": speaker, "homeId": home, "invite": invitation
                }))?
            );
        }
        ("move", [home, device, room]) => directory.move_device(home, device, room)?,
        ("revoke", [home, device]) => directory.revoke(home, device)?,
        ("play-alarm", [home, device, operation, ttl]) => println!(
            "{}",
            directory.queue_alarm(home, device, operation, ttl.parse()?)?
        ),
        ("command", [home, id]) => println!("{}", directory.command_status(home, id)?),
        ("presence", [home, user, device]) => {
            directory.observe_presence(home, user.parse()?, device)?
        }
        ("devices", [home]) => println!(
            "{}",
            serde_json::to_string_pretty(&directory.devices(home)?)?
        ),
        ("serve", [addr, cert, key, options @ ..]) => {
            let worker = match options {
                [] => None,
                [flag, args @ ..] if flag == "--voice-worker" && !args.is_empty() => {
                    Some(std::sync::Arc::from(args))
                }
                _ => bail!("{USAGE}"),
            };
            let tls = protocol::tls(Path::new(cert), Path::new(key))?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            protocol::serve(listener, tls, directory, worker).await?;
        }
        _ => bail!("{USAGE}"),
    }
    Ok(())
}
