//! The tray does each change on a new thread. Windows may unload COM libraries
//! in between, which once crashed the second look at the radios. This only
//! reads, so it is safe anywhere. It has its own file because any other thread
//! that uses COM would keep the libraries loaded.
#![cfg(windows)]
use tm_core::config::probe;
use tm_core::SettingId::*;

#[test]
fn survives_libraries_unloading_between_jobs() {
    for round in 0..4 {
        let seen = std::thread::spawn(|| {
            let b = tm_win::backend();
            [WifiRadio, BluetoothRadio, Brightness].map(|id| probe(&*b, id))
        });
        println!("round {round}: {:?}", seen.join().unwrap());
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}
