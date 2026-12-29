//! `netsh` is never started here: the runner is a fake.

use super::*;
use crate::cmd::FakeCmdRunner;
use crate::exporters::test_util::temp_dir;
use crate::wql::{row, s, FakeWmi, WmiError};

const NETSH: &str = "netsh.exe";

fn profile(name: &str, key: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\r\n<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\r\n\
         \t<name>{name}</name>\r\n\t<SSIDConfig><SSID><name>other</name></SSID></SSIDConfig>\r\n\
         \t<MSM><security>{key}</security></MSM>\r\n</WLANProfile>\r\n"
    )
}

fn utf16(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().flat_map(u16::to_le_bytes);
    [0xFF, 0xFE].into_iter().chain(units).collect()
}

#[test]
fn names_of_profiles() {
    for (name, expected) in [
        ("Home", "Home"),
        ("Кафе &amp; Ко", "Кафе & Ко"),
        ("&lt;a&gt; &quot;&apos;&#1040;&#x41;", "<a> \"'АA"),
    ] {
        let xml = profile(name, "");
        assert_eq!(wifi_profile_name(xml.as_bytes()).as_deref(), Some(expected));
        assert_eq!(wifi_profile_name(&utf16(&xml)).as_deref(), Some(expected));
    }
    let with_bom = format!("\u{feff}{}", profile("Home", ""));
    assert!(wifi_profile_name(with_bom.as_bytes()).is_some());
}

/// Otherwise `netsh` could see another name, and a network of the user would be replaced.
#[test]
fn unusual_profiles_have_no_name() {
    let good = profile("Home", "");
    for bad in [
        String::new(),
        "text".to_owned(),
        good.replace("<name>Home", "<!-- <name>Fake</name> --><name>Home"),
        good.replace("Home", "<![CDATA[Home]]>"),
        good.replace("?>", "?><!DOCTYPE a>"),
        good.replace("Home", ""),
        good.replace("Home", "a<b/>"),
        good.replace("Home", "a&evil;"),
        good.replace("Home", "a&#0;"),
        good.replace("Home", "a\nb"),
        good.replace("\t<name>Home", "\t<x/><name>Home"),
        good.replace("WLANProfile", "WLANProfiles"),
        good.replace("WLANProfile", "LANProfile"),
        good.split_once("Home").unwrap().0.to_owned(),
    ] {
        assert_eq!(wifi_profile_name(bad.as_bytes()), None, "{bad}");
    }
    assert_eq!(wifi_profile_name(b"\xff\xfe\x00"), None);
    assert_eq!(wifi_profile_name(b"<WLANProfile><name>\xff</name>"), None);
}

#[test]
fn only_an_encrypted_password_is_left_out() {
    let key = |protected: bool| {
        format!(
            "<sharedKey><protected>{protected}</protected><keyMaterial>k</keyMaterial></sharedKey>"
        )
    };
    let locked = wifi_profile_without_locked_key(profile("Home", &key(true)).as_bytes());
    assert_eq!(locked, Some(profile("Home", "").into_bytes()));
    for xml in [profile("Home", &key(false)), profile("Home", "")] {
        assert_eq!(wifi_profile_without_locked_key(xml.as_bytes()), None);
    }
}

#[test]
fn adapters() {
    let class = "MSFT_NetAdapter";
    let there = FakeWmi::new().rows(class, vec![row([("Name", s("Wi-Fi"))])]);
    assert_eq!(has_adapter(&there), Some(true));
    assert_eq!(
        has_adapter(&FakeWmi::new().rows(class, Vec::new())),
        Some(false)
    );
    let error = FakeWmi::new().error(class, WmiError::Timeout);
    assert_eq!(has_adapter(&error), None);
}

/// The class and its properties exist; the answer depends on the computer.
#[cfg(windows)]
#[test]
fn windows_knows_its_adapters() {
    assert!(has_wifi_adapter().is_some());
}

const LIST: &str = "\r\nПрофили интерфейса Беспроводная сеть:\r\n\r\n\
    Профили пользователей\r\n---------------------\r\n    <Отсутствует>\r\n\
    \x20   Все профили пользователей     : Дом\r\n\
    \x20   Профиль текущего пользователя : Max's iPhone ??\r\n";

/// `netsh` that lists [`LIST`] and writes the profiles of these networks.
fn netsh_with(exported: &'static [&'static str]) -> FakeCmdRunner {
    FakeCmdRunner::new().on(NETSH, move |cmd| {
        let args: Vec<_> = cmd.get_args().iter().map(|a| a.to_str().unwrap()).collect();
        let stdout = match args[..] {
            ["wlan", "show", "profiles"] => LIST,
            // Without `key=clear`.
            ["wlan", "export", "profile", folder] => {
                let folder = Path::new(folder.strip_prefix("folder=").unwrap());
                for (index, name) in exported.iter().enumerate() {
                    let file = folder.join(format!("{index}.xml"));
                    std::fs::write(file, profile(name, "")).unwrap();
                }
                ""
            }
            _ => panic!("{args:?}"),
        };
        Ok(CmdOutput {
            stdout: stdout.to_owned(),
            ..Default::default()
        })
    })
}

#[tokio::test]
async fn networks_with_any_name_are_found() {
    let cancel = CancellationToken::new();
    for (exported, is_known) in [(&["Дом", "Max’s iPhone 📱"][..], true), (&[], false)] {
        let dir = temp_dir();
        let env = Environment::fake(dir.path());
        let data = env.known_folder(KnownFolder::ProgramData).unwrap();
        let interface = data.join("Microsoft/Wlansvc/Profiles/Interfaces/{1}");
        std::fs::create_dir_all(&interface).unwrap();
        std::fs::write(interface.join("{2}.xml"), profile("Office", "")).unwrap();
        std::fs::write(interface.join("damaged.xml"), "?").unwrap();
        std::fs::write(interface.join("other.txt"), "?").unwrap();
        std::fs::write(interface.join("../file"), "?").unwrap();
        let folder = dir.path().join("export");
        std::fs::create_dir(&folder).unwrap();
        let office = ["Office".to_owned()].into();
        assert_eq!(saved_wifi_networks(&env).unwrap(), office);

        let runner = netsh_with(exported);
        let found = networks(&runner, &env, &folder, &cancel).await.unwrap();
        // The console shows it as `Max's iPhone ??`.
        for name in ["Дом", "Office", "Max’s iPhone 📱"] {
            assert!(found.may_contain(name), "{name}: {found:?}");
        }
        for name in ["Кот", "Домик", "Max’s iPad 📱", "", "office"] {
            assert!(!found.may_contain(name), "{name}: {found:?}");
        }
        assert_eq!(found.names.len(), if is_known { 3 } else { 1 });
        assert_eq!(found.unclear.len(), if is_known { 1 } else { 2 });
    }
}

#[tokio::test]
async fn without_the_service_there_is_no_list() {
    let env = Environment::fake(Path::new("root"));
    let runner = FakeCmdRunner::new().output(NETSH, 1, LIST);
    let folder = Path::new("folder");
    let result = networks(&runner, &env, folder, &CancellationToken::new()).await;
    assert!(matches!(result, Err(ExportError::NotAvailable)));
    assert_eq!(runner.calls().len(), 1);
}

#[tokio::test]
async fn adds_a_profile() {
    let env = Environment::fake(Path::new("root"));
    let runner = FakeCmdRunner::new().output(NETSH, 1, "secret text of netsh");
    let file = Path::new(r"D:\data dir\1.xml");
    let code = add_profile(&runner, &env, file, &CancellationToken::new()).await;
    assert_eq!(code.unwrap(), 1);
    let args = [
        "wlan",
        "add",
        "profile",
        r"filename=D:\data dir\1.xml",
        "user=current",
    ];
    assert_eq!(runner.calls()[0].1, args);
    let mut env = env;
    env.known_folders.remove(&KnownFolder::WinDir);
    let result = add_profile(&runner, &env, file, &CancellationToken::new()).await;
    assert!(matches!(result, Err(ExportError::Io(_))));
}
