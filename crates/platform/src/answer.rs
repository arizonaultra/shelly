//! Answering a message from its notification, the way Windows itself hands an answer to the program:
//! with a call to the object the program has registered for that. Nothing goes through the network
//! here, and nothing is kept.
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Notifications::{INotificationActivationCallback, NOTIFICATION_USER_INPUT_DATA};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

/// The programs whose object is known. Telegram names it only in its shortcut.
const KNOWN: [(&str, GUID); 1] = [("Telegram.TelegramDesktop", GUID::from_u128(0xF11932D3_6110_4BBC_9B02_B2EC07A1BD19))];

pub fn takes(aumid: &str) -> bool {
    KNOWN.iter().any(|k| k.0 == aumid)
}
/// Hand it over. `Ok` says that the program took it, not that it did something with it. This waits for
/// the program, so it is for a thread of its own.
pub fn give(aumid: &str, args: &str, input: Option<(&str, &str)>) -> Result<()> {
    let id = KNOWN.iter().find(|k| k.0 == aumid).ok_or_else(|| Error::from(windows::Win32::Foundation::E_INVALIDARG))?.1;
    unsafe {
        // The mode does not matter; it may be set already.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        call(&id, aumid, args, input)
    }
}
unsafe fn call(id: &GUID, aumid: &str, args: &str, input: Option<(&str, &str)>) -> Result<()> {
    // Only one that runs already.
    let to: INotificationActivationCallback = CoCreateInstance(id, None, CLSCTX_LOCAL_SERVER)?;
    // It may want to show the chat.
    let _ = AllowSetForegroundWindow(ASFW_ANY);
    let (aumid, args) = (HSTRING::from(aumid), HSTRING::from(args));
    let words = input.map(|(k, v)| (HSTRING::from(k), HSTRING::from(v)));
    let data: Vec<_> = words.iter().map(|(k, v)| NOTIFICATION_USER_INPUT_DATA { Key: PCWSTR(k.as_ptr()), Value: PCWSTR(v.as_ptr()) }).collect();
    to.Activate(&aumid, &args, &data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::Mutex;
    use std::time::Duration;
    use windows::Win32::Foundation::CLASS_E_NOAGGREGATION;
    use windows::Win32::UI::Notifications::INotificationActivationCallback_Impl;

    type Got = (String, String, Vec<(String, String)>);
    static TO: Mutex<Option<Sender<Got>>> = Mutex::new(None);

    #[implement(INotificationActivationCallback)]
    struct Program;
    impl INotificationActivationCallback_Impl for Program_Impl {
        fn Activate(&self, a: &PCWSTR, b: &PCWSTR, data: *const NOTIFICATION_USER_INPUT_DATA, n: u32) -> Result<()> {
            let s = |p: &PCWSTR| unsafe { p.to_string() }.unwrap();
            let data = if n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(data, n as usize) } };
            let got = (s(a), s(b), data.iter().map(|d| (s(&d.Key), s(&d.Value))).collect());
            TO.lock().unwrap().as_ref().unwrap().send(got).unwrap();
            Ok(())
        }
    }
    #[implement(IClassFactory)]
    struct Factory;
    impl IClassFactory_Impl for Factory_Impl {
        fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut core::ffi::c_void) -> Result<()> {
            if outer.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let p: IUnknown = Program.into();
            unsafe { p.query(iid, out).ok() }
        }
        fn LockServer(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
    }

    /// Like Telegram: an object that is in no registry, only there while the program runs.
    #[test]
    fn a_running_program_gets_the_answer() {
        const ID: GUID = GUID::from_u128(0x5b0c3f0e_7d0b_4b62_9d53_3f6f0c5e1a77);
        let (tx, rx) = channel();
        *TO.lock().unwrap() = Some(tx);
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            assert!(call(&ID, "a", "b", None).is_err(), "nobody is there yet");
            let f: IClassFactory = Factory.into();
            let on = CoRegisterClassObject(&ID, &f, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE).unwrap();
            let text = "Привет! \"ок\" & 👍";
            let r = std::thread::spawn(move || {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
                call(&ID, "App", "action=reply&msg=1", Some(("fastReply", text)))
            });
            r.join().unwrap().unwrap();
            let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(got, ("App".into(), "action=reply&msg=1".into(), vec![("fastReply".into(), text.into())]));
            CoRevokeClassObject(on).unwrap();
        }
    }
    #[test]
    fn strangers_get_nothing() {
        assert!(takes("Telegram.TelegramDesktop") && !takes("Slack"));
        assert!(give("Slack", "a", None).is_err());
    }
}
