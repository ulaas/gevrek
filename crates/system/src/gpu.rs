//! What the panel's module `gpu` shows of the graphics card: how busy it
//! is, how full its own memory, and how warm it is, where that is known.
//!
//! On Windows the card is read as the Task Manager reads it, from the
//! system's performance counters (`GPU Engine`, `GPU Adapter Memory`),
//! for every maker's card alike; how much memory the card has is told by
//! DXGI. Of several cards the one with the most memory of its own is
//! shown (the one games run on, beside the processor's own). Windows has
//! no word for everyone on how warm a card is: it is left out there.
//!
//! On Linux an NVIDIA card is asked of its driver's own program
//! (`nvidia-smi`); another card (AMD's) of the kernel's files under
//! `/sys/class/drm`. A card that tells neither (Intel's, so far) is not
//! shown. On other systems there is nothing here yet.

/// The graphics card, as it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gpu {
    /// How busy it is, in percent: its busiest kind of work (drawing,
    /// copying, making video...), as the Task Manager tells it.
    pub busy: u8,
    /// How full its own memory is, in percent (`None`: nothing says, or
    /// it has none of its own).
    pub memory: Option<u8>,
    /// How warm it is, in degrees Celsius (`None`: nothing says).
    pub temperature: Option<u8>,
}

/// `used` of `total`, in percent (`None` where there is no total).
pub fn percent(used: u64, total: u64) -> Option<u8> {
    (total > 0).then(|| ((used.min(total) as f64 / total as f64) * 100.0).round() as u8)
}

/// What `nvidia-smi --query-gpu=utilization.gpu,memory.used,memory.total,
/// temperature.gpu --format=csv,noheader,nounits` writes, as the first
/// card it names. (A value it does not know it writes as `[N/A]`.)
pub fn parse_nvidia_smi(text: &str) -> Option<Gpu> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let values: Vec<Option<u64>> = line
        .split(',')
        .map(|value| {
            value
                .trim()
                .parse::<f64>()
                .ok()
                .map(|value| value.max(0.0) as u64)
        })
        .collect();
    let busy = (*values.first()?)?;
    let memory = match (
        values.get(1).copied().flatten(),
        values.get(2).copied().flatten(),
    ) {
        (Some(used), Some(total)) => percent(used, total),
        _ => None,
    };
    Some(Gpu {
        busy: busy.min(100) as u8,
        memory,
        temperature: values
            .get(3)
            .copied()
            .flatten()
            .map(|degrees| degrees.min(255) as u8),
    })
}

/// How busy a card is by its engines, as the performance counter `GPU
/// Engine(*)\Utilization Percentage` tells them: one value for each
/// program on each engine (`pid_1234_luid_0x00000000_0x0000d1b8_phys_0_
/// eng_0_engtype_3D`). The programs' shares of an engine are added up;
/// the card is as busy as its busiest engine. `luid`: only the card of
/// this name (`luid_0x00000000_0x0000d1b8`); `None`: every card.
pub fn busy_of_engines<'a>(
    engines: impl IntoIterator<Item = (&'a str, f64)>,
    luid: Option<&str>,
) -> u8 {
    let mut engine_busy: std::collections::HashMap<String, f64> = Default::default();
    for (name, value) in engines {
        let name = name.to_ascii_lowercase();
        let Some(at) = name.find("luid_") else {
            continue;
        };
        let engine = &name[at..];
        if luid.is_some_and(|luid| !engine.starts_with(&luid.to_ascii_lowercase())) {
            continue;
        }
        if value.is_finite() && value > 0.0 {
            *engine_busy.entry(engine.to_string()).or_default() += value;
        }
    }
    engine_busy
        .values()
        .fold(0.0_f64, |most, &busy| most.max(busy))
        .round()
        .clamp(0.0, 100.0) as u8
}

/// The name the performance counters give the card of this LUID.
pub fn luid_name(high: i32, low: u32) -> String {
    format!("luid_0x{:08x}_0x{low:08x}", high as u32)
}

pub use platform::GpuWatch;

#[cfg(windows)]
mod platform {
    use super::{busy_of_engines, luid_name, percent, Gpu};
    use windows::core::w;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_FMT_LARGE,
        PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    };

    /// The card that is shown: its name to the counters, and how much
    /// memory it has of its own, in bytes.
    struct Card {
        luid: String,
        memory: u64,
    }

    /// The card with the most memory of its own (no card of software).
    fn card() -> Option<Card> {
        // SAFETY: no arguments but the interface asked for.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        let mut best: Option<Card> = None;
        for index in 0.. {
            // SAFETY: an index; past the last card it says so.
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
                break;
            };
            // SAFETY: an adapter the factory gave.
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let memory = desc.DedicatedVideoMemory as u64;
            if best.as_ref().is_none_or(|best| memory > best.memory) {
                best = Some(Card {
                    luid: luid_name(desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart),
                    memory,
                });
            }
        }
        best
    }

    /// The values of a counter with `*` for its instance, by instance.
    fn values<T>(
        counter: PDH_HCOUNTER,
        format: PDH_FMT,
        value: impl Fn(&PDH_FMT_COUNTERVALUE_ITEM_W) -> T,
    ) -> Vec<(String, T)> {
        let (mut bytes, mut count) = (0u32, 0u32);
        // SAFETY: no buffer: it says how large one must be.
        let asked =
            unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, None) };
        if asked != PDH_MORE_DATA || bytes == 0 {
            return Vec::new();
        }
        // (In items, so that it lies as they must; the names come after
        // them, in the same buffer.)
        let size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> =
            Vec::with_capacity((bytes as usize).div_ceil(size));
        // SAFETY: a buffer as large as it asked for.
        let read = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                format,
                &mut bytes,
                &mut count,
                Some(buffer.as_mut_ptr()),
            )
        };
        if read != 0 {
            return Vec::new();
        }
        // SAFETY: it wrote `count` items.
        let items = unsafe { std::slice::from_raw_parts(buffer.as_ptr(), count as usize) };
        items
            .iter()
            .filter(|item| item.FmtValue.CStatus == 0)
            .map(|item| {
                // SAFETY: the name it wrote, in the same buffer.
                let name = unsafe { item.szName.to_string() }.unwrap_or_default();
                (name, value(item))
            })
            .collect()
    }

    /// The card, watched from one asking to the next: the counters of how
    /// busy it is tell the time between two askings.
    pub struct GpuWatch {
        query: PDH_HQUERY,
        engines: PDH_HCOUNTER,
        memory_used: PDH_HCOUNTER,
        card: Option<Card>,
    }

    impl GpuWatch {
        /// `None`: the system has no counters for graphics cards.
        pub fn new() -> Option<Self> {
            let mut query = PDH_HQUERY::default();
            // SAFETY: a place for the query.
            if unsafe { PdhOpenQueryW(None, 0, &mut query) } != 0 {
                return None;
            }
            let (mut engines, mut memory_used) = (PDH_HCOUNTER::default(), PDH_HCOUNTER::default());
            // SAFETY: the query just opened, and places for its counters.
            let added = unsafe {
                PdhAddEnglishCounterW(
                    query,
                    w!("\\GPU Engine(*)\\Utilization Percentage"),
                    0,
                    &mut engines,
                )
            };
            if added != 0 {
                // SAFETY: the query opened above, closed once.
                unsafe { PdhCloseQuery(query) };
                log::debug!("the system has no counters for graphics cards ({added:#x})");
                return None;
            }
            // (Without it: how busy, and not how full.)
            // SAFETY: as above.
            let memory = unsafe {
                PdhAddEnglishCounterW(
                    query,
                    w!("\\GPU Adapter Memory(*)\\Dedicated Usage"),
                    0,
                    &mut memory_used,
                )
            };
            if memory != 0 {
                memory_used = PDH_HCOUNTER::default();
            }
            // (The first collection: what the next one is held against.)
            // SAFETY: the query opened above.
            unsafe { PdhCollectQueryData(query) };
            Some(Self {
                query,
                engines,
                memory_used,
                card: card(),
            })
        }

        /// The card as it is now (the first time: as idle).
        pub fn gpu(&mut self) -> Option<Gpu> {
            // SAFETY: the query this holds.
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return None;
            }
            let luid = self.card.as_ref().map(|card| card.luid.as_str());
            let engines = values(self.engines, PDH_FMT_DOUBLE, |item| {
                // SAFETY: asked for as a double.
                unsafe { item.FmtValue.Anonymous.doubleValue }
            });
            let busy = busy_of_engines(
                engines.iter().map(|(name, value)| (name.as_str(), *value)),
                luid,
            );
            let memory = match (&self.card, self.memory_used) {
                (Some(card), counter) if !counter.is_invalid() => {
                    let used: u64 = values(counter, PDH_FMT_LARGE, |item| {
                        // SAFETY: asked for as a large number.
                        unsafe { item.FmtValue.Anonymous.largeValue }.max(0) as u64
                    })
                    .into_iter()
                    .filter(|(name, _)| name.to_ascii_lowercase().starts_with(&card.luid))
                    .map(|(_, used)| used)
                    .sum();
                    percent(used, card.memory)
                }
                _ => None,
            };
            Some(Gpu {
                busy,
                memory,
                temperature: None,
            })
        }
    }

    impl Drop for GpuWatch {
        fn drop(&mut self) {
            // SAFETY: the query opened in `new`, closed once.
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{parse_nvidia_smi, percent, Gpu};
    use std::path::Path;

    /// What the kernel says of one card (AMD's): how busy, its memory,
    /// how warm.
    fn card_of(device: &Path) -> Option<(u64, Gpu)> {
        let read = |name: &str| -> Option<u64> {
            std::fs::read_to_string(device.join(name))
                .ok()?
                .trim()
                .parse()
                .ok()
        };
        let busy = read("gpu_busy_percent")?;
        let total = read("mem_info_vram_total").unwrap_or(0);
        let memory = read("mem_info_vram_used").and_then(|used| percent(used, total));
        // (In thousandths of a degree.)
        let temperature = std::fs::read_dir(device.join("hwmon"))
            .ok()?
            .flatten()
            .find_map(|hwmon| {
                std::fs::read_to_string(hwmon.path().join("temp1_input"))
                    .ok()?
                    .trim()
                    .parse::<i64>()
                    .ok()
            })
            .map(|milli| (milli / 1000).clamp(0, 255) as u8);
        Some((
            total,
            Gpu {
                busy: busy.min(100) as u8,
                memory,
                temperature,
            },
        ))
    }

    /// Of the cards the kernel tells of, the one with the most memory.
    fn by_the_kernel() -> Option<Gpu> {
        std::fs::read_dir("/sys/class/drm")
            .ok()?
            .flatten()
            .filter(|entry| {
                entry.file_name().to_str().is_some_and(|name| {
                    name.strip_prefix("card").is_some_and(|number| {
                        !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
                    })
                })
            })
            .filter_map(|entry| card_of(&entry.path().join("device")))
            .max_by_key(|(memory, _)| *memory)
            .map(|(_, gpu)| gpu)
    }

    fn by_nvidia() -> Option<Gpu> {
        let output = std::process::Command::new("nvidia-smi")
            .args([
                "--query-gpu=utilization.gpu,memory.used,memory.total,temperature.gpu",
                "--format=csv,noheader,nounits",
            ])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| parse_nvidia_smi(&String::from_utf8_lossy(&output.stdout)))?
    }

    /// The card, asked again and again.
    pub struct GpuWatch {
        /// The machine has NVIDIA's driver, and its program answers.
        nvidia: bool,
    }

    impl GpuWatch {
        pub fn new() -> Option<Self> {
            Some(Self {
                nvidia: Path::new("/proc/driver/nvidia").exists(),
            })
        }

        pub fn gpu(&mut self) -> Option<Gpu> {
            if self.nvidia {
                if let Some(gpu) = by_nvidia() {
                    return Some(gpu);
                }
                // (Not asked again: the kernel's files from now on.)
                self.nvidia = false;
            }
            by_the_kernel()
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::Gpu;

    pub struct GpuWatch;

    impl GpuWatch {
        pub fn new() -> Option<Self> {
            None
        }

        pub fn gpu(&mut self) -> Option<Gpu> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_nvidia_smi_writes_is_read() {
        assert_eq!(
            parse_nvidia_smi("37, 5120, 16384, 61\n"),
            Some(Gpu {
                busy: 37,
                memory: Some(31),
                temperature: Some(61)
            })
        );
        // What it does not know, it says it does not.
        assert_eq!(
            parse_nvidia_smi("5, [N/A], [N/A], [N/A]\n"),
            Some(Gpu {
                busy: 5,
                memory: None,
                temperature: None
            })
        );
        // Two cards: the first.
        assert_eq!(
            parse_nvidia_smi("\n90, 1, 2, 80\n10, 1, 2, 40\n").map(|gpu| gpu.busy),
            Some(90)
        );
        assert_eq!(parse_nvidia_smi(""), None);
        assert_eq!(parse_nvidia_smi("No devices were found"), None);
    }

    #[test]
    fn a_card_is_as_busy_as_its_busiest_engine_with_every_program_on_it() {
        let card = "luid_0x00000000_0x000285bf";
        let engines = [
            // Two programs drawing: one engine, 30 % and 25 %.
            (
                "pid_1_luid_0x00000000_0x000285BF_phys_0_eng_0_engtype_3D",
                30.0,
            ),
            (
                "pid_2_luid_0x00000000_0x000285bf_phys_0_eng_0_engtype_3D",
                25.0,
            ),
            // Making video: another engine, less busy.
            (
                "pid_3_luid_0x00000000_0x000285bf_phys_0_eng_4_engtype_VideoDecode",
                40.0,
            ),
            // Another card, busier: not this one.
            (
                "pid_4_luid_0x00000000_0x0002b9fc_phys_0_eng_0_engtype_3D",
                99.0,
            ),
            ("what is not an engine", 100.0),
        ];
        assert_eq!(busy_of_engines(engines, Some(card)), 55);
        assert_eq!(busy_of_engines(engines, None), 99);
        // (More than all of it is all of it.)
        assert_eq!(
            busy_of_engines(
                [("pid_1_luid_x_eng_0", 80.0), ("pid_2_luid_x_eng_0", 70.0)],
                None
            ),
            100
        );
        assert_eq!(busy_of_engines([], None), 0);
    }

    #[test]
    fn the_card_here_is_read_or_nothing_is_said() {
        // (Whatever card the machine has, or none: nothing goes wrong.)
        let Some(mut watch) = GpuWatch::new() else {
            return;
        };
        let _ = watch.gpu();
        std::thread::sleep(std::time::Duration::from_millis(300));
        if let Some(gpu) = watch.gpu() {
            eprintln!("the card here: {gpu:?}");
            assert!(gpu.busy <= 100 && gpu.memory.is_none_or(|memory| memory <= 100));
        }
    }

    #[test]
    fn a_card_is_named_as_the_counters_name_it() {
        assert_eq!(luid_name(0, 0x285bf), "luid_0x00000000_0x000285bf");
        assert_eq!(luid_name(-1, 1), "luid_0xffffffff_0x00000001");
        assert_eq!(percent(1, 4), Some(25));
        assert_eq!(percent(5, 4), Some(100));
        assert_eq!(percent(1, 0), None);
    }
}
