//! The recovery packages page: the official full recovery ROMs XM
//! Firmware Updater lists for this phone, the detail page of one, and
//! downloading it into internal storage.

use super::*;
use skyward_net::firmware::{Recovery, Rom, Speed};

/// How far reading the list of recovery packages has come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FirmwareListing {
    #[default]
    Idle,
    Loading,
    /// The site could not be asked, or its answer not read: why.
    Failed(String),
    Ready(Vec<Rom>),
}

/// How far a manual speed test of the download servers has come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FirmwareSpeedState {
    #[default]
    Idle,
    Testing,
    Done(Vec<Speed>),
    Failed(String),
}

/// How far reading one recovery package's own page has come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FirmwareDetail {
    #[default]
    Idle,
    Loading,
    Failed(String),
    Ready(Recovery),
}

impl App {
    /// What the firmware site answered for this phone.
    pub fn firmware_listed(&mut self, answer: Result<Vec<Rom>, String>) {
        self.state.firmware = match answer {
            Ok(entries) => FirmwareListing::Ready(entries),
            Err(why) => FirmwareListing::Failed(why),
        };
        if self.screen() == Screen::Firmware {
            self.refresh();
        }
    }

    /// What the manual speed test of the download servers gave.
    pub fn firmware_speed_tested(&mut self, answer: Result<Vec<Speed>, String>) {
        self.state.firmware_speed = match answer {
            Ok(speeds) => FirmwareSpeedState::Done(speeds),
            Err(why) => FirmwareSpeedState::Failed(why),
        };
        if self.screen() == Screen::FirmwareServers {
            self.refresh();
        }
    }

    /// What one version's page answered: its full recovery package.
    pub fn firmware_read(&mut self, page: &str, answer: Result<Recovery, String>) {
        if self.state.firmware_selected.as_ref().is_none_or(|rom| rom.href != page) {
            return;
        }
        self.state.firmware_detail = match answer {
            Ok(recovery) => FirmwareDetail::Ready(recovery),
            Err(why) => FirmwareDetail::Failed(why),
        };
        if self.screen() == Screen::FirmwareDetail {
            self.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    fn rom(version: &str, region: &str) -> Rom {
        Rom {
            version: version.into(),
            codename: "myron".into(),
            region: region.into(),
            branch: "stable".into(),
            android: "17.0".into(),
            date: "2026-11-24".into(),
            href: format!("/hyperos/myron/stable/{version}/"),
        }
    }

    #[test]
    fn the_recovery_packages_page_lists_the_phones_roms_and_downloads_one() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Firmware, W, H, PPD);
        app.state.wlan = Some(connected("Skyward"));
        app.state.data = Data::Open;
        assert_eq!(app.arrive(), vec![Effect::ListFirmware]);
        app.firmware_listed(Ok(vec![rom("OS4.0.8.0.XPMCNXM", "China"), rom("OS4.0.2.0.XPMMIXM", "Global")]));
        assert_eq!(app.frame(&f, &i).title, "官方包下载");
        let fx = tap(&mut app, &f, &i, Action::FirmwareOpen(1));
        assert_eq!(fx, vec![Effect::ReadFirmware { page: "/hyperos/myron/stable/OS4.0.2.0.XPMMIXM/".into() }]);
        assert_eq!(app.screen(), Screen::FirmwareDetail);
        app.firmware_read("/hyperos/myron/stable/OS4.0.2.0.XPMMIXM/", Ok(Recovery { href: "/go/r1/".into(), size: 4_000_000_000, md5: "abc".into() }));
        let fx = tap(&mut app, &f, &i, Action::FirmwareDownload);
        assert_eq!(fx, vec![Effect::DownloadFirmware { page: "/hyperos/myron/stable/OS4.0.2.0.XPMMIXM/".into() }]);
        assert!(app.state.downloading_package());
        app.package_progress(Progress::Downloading { done: 1, total: 2 }, 1);
        assert_eq!(tap(&mut app, &f, &i, Action::StopPackageDownload), vec![Effect::StopPackageDownload]);
        app.package_ended(DownloadEnd::Downloaded, Some("Download/rom.zip".into()), 1000);
        assert_eq!(app.state.pkg_saved, Some(("Download/rom.zip".into(), 2)));
        let fx = tap_at(&mut app, &f, &i, Action::InstallPackage, 2000);
        assert!(matches!(fx.as_slice(), [Effect::InstallFile(Place::Storage, path)] if path == "Download/rom.zip"));
    }
}
