//! Processes of the job account, as seen at one moment.

use proto::Process;

/// The most characters of an image name that are kept.
const MAX_IMAGE: usize = 260;
/// Room for the process list in one reply, well under the line limit of the pipe.
const MAX_LIST_BYTES: usize = 48 * 1024;
/// What one entry costs besides its image name.
const ENTRY_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub pid: u32,
    /// The creation time as a Windows `FILETIME`. Absent when it could not be read.
    pub created: Option<u64>,
    pub image: String,
}

impl Seen {
    #[must_use]
    pub fn new(pid: u32, created: Option<u64>, image: &str) -> Self {
        Self {
            pid,
            created,
            image: image.chars().take(MAX_IMAGE).collect(),
        }
    }

    /// Whether both are one process. The creation time tells a reused pid apart. Without any
    /// creation time the image name has to do.
    fn is(&self, other: &Self) -> bool {
        self.pid == other.pid
            && self.created == other.created
            && (self.created.is_some() || self.image == other.image)
    }
}

/// The processes of `now` that are not in `baseline`.
#[must_use]
pub fn newcomers(baseline: &[Seen], now: Vec<Seen>) -> Vec<Seen> {
    now.into_iter()
        .filter(|process| !baseline.iter().any(|old| old.is(process)))
        .collect()
}

/// The list as it goes into a reply, cut off where the reply would grow too long. An image name
/// is a file name, so encoding it as JSON does not make it longer.
#[must_use]
pub fn reply_list(seen: &[Seen]) -> Vec<Process> {
    let mut bytes = 0;
    seen.iter()
        .take_while(|process| {
            bytes += process.image.len() + ENTRY_BYTES;
            bytes <= MAX_LIST_BYTES
        })
        .map(|process| Process {
            pid: process.pid,
            image: process.image.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(pid: u32, created: Option<u64>) -> Seen {
        Seen::new(pid, created, "a.exe")
    }

    #[test]
    fn same_pid_and_creation_time_is_not_a_leftover() {
        let baseline = [seen(4, Some(100)), seen(8, Some(200))];
        // The image name does not matter when the creation time is known.
        let now = vec![seen(8, Some(200)), Seen::new(4, Some(100), "b.exe")];
        assert_eq!(newcomers(&baseline, now), []);
    }

    #[test]
    fn reused_and_new_pids_are_leftovers() {
        let baseline = [seen(4, Some(100))];
        let now = vec![seen(4, Some(101)), seen(12, Some(100)), seen(4, Some(100))];
        assert_eq!(
            newcomers(&baseline, now),
            [seen(4, Some(101)), seen(12, Some(100))]
        );
    }

    #[test]
    fn empty_baseline_makes_everything_a_leftover() {
        let now = vec![seen(4, Some(100)), seen(8, None)];
        assert_eq!(newcomers(&[], now.clone()), now);
    }

    #[test]
    fn a_process_that_disappeared_is_not_reported() {
        let baseline = [seen(4, Some(100)), seen(8, Some(200))];
        assert_eq!(newcomers(&baseline, vec![seen(4, Some(100))]), []);
        assert_eq!(newcomers(&baseline, Vec::new()), []);
    }

    #[test]
    fn without_a_creation_time_the_image_name_decides() {
        let baseline = [seen(4, None), seen(8, Some(200))];
        let now = vec![
            seen(4, None),
            Seen::new(4, None, "b.exe"),
            seen(4, Some(100)),
            seen(8, None),
        ];
        assert_eq!(newcomers(&baseline, now.clone()), now[1..]);
    }

    #[test]
    fn image_names_are_cut() {
        let image = "\u{e9}".repeat(MAX_IMAGE + 1);
        let process = Seen::new(1, None, &image);
        assert_eq!(process.image.chars().count(), MAX_IMAGE);
    }

    #[test]
    fn reply_list_stops_at_its_limit() {
        // 16 bytes of name make 48 per entry, so the limit is met exactly.
        let fit = MAX_LIST_BYTES / (16 + ENTRY_BYTES);
        let all: Vec<Seen> = (0..)
            .take(fit + 1)
            .map(|pid| Seen::new(pid, None, "0123456789ab.exe"))
            .collect();
        assert_eq!(reply_list(&all[..fit]).len(), fit);
        let cut = reply_list(&all);
        assert_eq!(cut.len(), fit);
        assert_eq!(
            cut.last().map(|p| (p.pid as usize, p.image.as_str())),
            Some((fit - 1, "0123456789ab.exe"))
        );
    }
}
