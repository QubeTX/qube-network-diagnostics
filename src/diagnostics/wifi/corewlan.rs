use objc2::rc::autoreleasepool;
use objc2_core_wlan::{CWChannelBand, CWInterface, CWPHYMode, CWSecurity, CWWiFiClient};
use tokio::sync::{oneshot, Semaphore};

use super::{assess_signal, dbm, visible_ssid, WifiLink};

// A system XPC call can stall. Give the scan a deadline and allow at most one
// outstanding native read, even across cancelled scans. A detached OS thread
// cannot hold Tokio runtime shutdown open. Only owned Rust values leave it.
static READER: Semaphore = Semaphore::const_new(1);

pub(super) async fn collect() -> Option<Vec<WifiLink>> {
    bounded_read(&READER, super::util::QUICK, || {
        autoreleasepool(|_| read_radios())
    })
    .await
}

async fn bounded_read(
    reader: &'static Semaphore,
    timeout: std::time::Duration,
    read: impl FnOnce() -> Option<Vec<WifiLink>> + Send + 'static,
) -> Option<Vec<WifiLink>> {
    let permit = reader.try_acquire().ok()?;
    let (send, receive) = oneshot::channel();
    std::thread::Builder::new()
        .name("nd300-corewlan".into())
        .spawn(move || {
            let _permit = permit;
            let _ = send.send(read());
        })
        .ok()?;
    tokio::time::timeout(timeout, receive).await.ok()?.ok()?
}

fn read_radios() -> Option<Vec<WifiLink>> {
    // SAFETY: these read-only selectors are available at both Mac deployment
    // targets. Retained framework objects stay on the calling thread.
    let radios = unsafe { CWWiFiClient::sharedWiFiClient().interfaces() }?;
    let mut links = Vec::new();
    let mut powered = false;
    for i in 0..radios.count() {
        let radio = radios.objectAtIndex(i);
        if !unsafe { radio.powerOn() } {
            continue;
        }
        powered = true;
        if let Some(link) = read_link(&radio) {
            links.push(link);
        }
    }
    // A powered radio can withhold its live readings. The existing profiler
    // path can distinguish that case from a disconnected interface.
    if links.is_empty() && powered {
        None
    } else {
        Some(links)
    }
}

fn read_link(radio: &CWInterface) -> Option<WifiLink> {
    // SAFETY: radio was vended by CWWiFiClient. These getters read the
    // associated link and require no network scan or location request.
    unsafe {
        let interface = radio.interfaceName()?.to_string();
        let channel_info = radio.wlanChannel()?;
        let channel = u32::try_from(channel_info.channelNumber())
            .ok()
            .filter(|v| *v > 0)?;
        let rssi_dbm = dbm(i32::try_from(radio.rssiValue()).ok());
        let noise_dbm = dbm(i32::try_from(radio.noiseMeasurement()).ok());
        let rate = radio.transmitRate();
        let tx_rate_mbps = (rate.is_finite() && rate > 0.0).then_some(rate);
        let phy = radio.activePHYMode();
        if rssi_dbm.is_none() && tx_rate_mbps.is_none() && phy == CWPHYMode::ModeNone {
            return None;
        }
        let security = security_name(radio.security()).map(str::to_owned);
        let (assessment, level) = assess_signal(None, rssi_dbm, security.as_deref());
        Some(WifiLink {
            interface,
            ssid: radio.ssid().and_then(|s| visible_ssid(&s.to_string())),
            bssid: radio.bssid().and_then(|s| visible_ssid(&s.to_string())),
            signal_pct: None,
            rssi_dbm,
            noise_dbm,
            snr_db: rssi_dbm
                .zip(noise_dbm)
                .map(|(signal, noise)| signal - noise),
            channel: Some(channel),
            band: match channel_info.channelBand() {
                CWChannelBand::Band2GHz => Some("2.4 GHz"),
                CWChannelBand::Band5GHz => Some("5 GHz"),
                CWChannelBand::Band6GHz => Some("6 GHz"),
                _ => None,
            }
            .map(str::to_owned),
            phy_mode: match phy {
                CWPHYMode::Mode11a => Some("802.11a"),
                CWPHYMode::Mode11b => Some("802.11b"),
                CWPHYMode::Mode11g => Some("802.11g"),
                CWPHYMode::Mode11n => Some("802.11n"),
                CWPHYMode::Mode11ac => Some("802.11ac"),
                CWPHYMode::Mode11ax => Some("802.11ax"),
                CWPHYMode(7) => Some("802.11be"), // kCWPHYMode11be in newer SDKs
                _ => None,
            }
            .map(str::to_owned),
            security,
            rx_rate_mbps: None,
            tx_rate_mbps,
            assessment,
            level,
        })
    }
}

fn security_name(value: CWSecurity) -> Option<&'static str> {
    Some(match value {
        CWSecurity::None => "Open",
        CWSecurity::WEP => "WEP",
        CWSecurity::DynamicWEP => "Dynamic WEP",
        CWSecurity::WPAPersonal => "WPA Personal",
        CWSecurity::WPAPersonalMixed => "WPA/WPA2 Personal",
        CWSecurity::WPA2Personal => "WPA2 Personal",
        CWSecurity::Personal => "Personal",
        CWSecurity::WPAEnterprise => "WPA Enterprise",
        CWSecurity::WPAEnterpriseMixed => "WPA/WPA2 Enterprise",
        CWSecurity::WPA2Enterprise => "WPA2 Enterprise",
        CWSecurity::Enterprise => "Enterprise",
        CWSecurity::WPA3Personal => "WPA3 Personal",
        CWSecurity::WPA3Enterprise => "WPA3 Enterprise",
        CWSecurity::WPA3Transition => "WPA2/WPA3 Personal",
        CWSecurity::OWE => "Enhanced Open",
        CWSecurity::OWETransition => "Enhanced Open Transition",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[tokio::test]
    async fn timeouts_and_cancellation_do_not_start_another_stalled_reader() {
        static SLOT: Semaphore = Semaphore::const_new(1);
        for cancel in [false, true] {
            let (release, wait) = mpsc::channel();
            let (started, entered) = oneshot::channel();
            let timeout = if cancel {
                Duration::from_secs(30)
            } else {
                Duration::from_millis(50)
            };
            let scan = tokio::spawn(bounded_read(&SLOT, timeout, move || {
                let _ = started.send(());
                wait.recv().ok()?;
                Some(Vec::new())
            }));
            entered.await.unwrap();
            if cancel {
                scan.abort();
                assert!(scan.await.unwrap_err().is_cancelled());
            } else {
                assert!(scan.await.unwrap().is_none());
            }
            assert!(
                bounded_read(&SLOT, timeout, || panic!("reader already active"))
                    .await
                    .is_none()
            );
            release.send(()).unwrap();
            // Wait for the real call to exit before a new scan can own the slot.
            drop(
                tokio::time::timeout(Duration::from_secs(5), SLOT.acquire())
                    .await
                    .unwrap()
                    .unwrap(),
            );
            assert!(
                bounded_read(&SLOT, Duration::from_secs(5), || Some(Vec::new()))
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
    }
}
