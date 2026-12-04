//! Network throughput via the IP Helper API (`GetIfTable2`).

use crate::collectors::NetworkCollector;
use crate::error::{CollectError, CollectorResult};
use crate::model::{InterfaceStats, NetworkStats};
use crate::platform::windows::util::from_wide;
use std::time::Instant;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2Ex, MibIfTableNormal, MIB_IF_TABLE2,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;

const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;
// MIB_IF_ROW2::InterfaceAndOperStatusFlags bit positions from netioapi.h.
const FLAG_FILTER_INTERFACE: u8 = 0x02;
const FLAG_CONNECTOR_PRESENT: u8 = 0x04;

pub struct WindowsNetworkCollector {
    previous: Option<(Instant, u64, u64)>,
}

impl WindowsNetworkCollector {
    pub fn new() -> Self {
        Self { previous: None }
    }
}

impl Default for WindowsNetworkCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkCollector for WindowsNetworkCollector {
    fn collect(&mut self) -> CollectorResult<NetworkStats> {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        // SAFETY: The API allocates the table and writes its pointer.
        let status = unsafe { GetIfTable2Ex(MibIfTableNormal, &mut table_ptr) };
        if status != 0 || table_ptr.is_null() {
            return Err(CollectError::api("GetIfTable2Ex", status));
        }

        // SAFETY: On success GetIfTable2Ex returns a valid table with
        // `NumEntries` contiguous rows; it is freed below exactly once.
        let table = unsafe { &*table_ptr };
        let rows = unsafe { std::slice::from_raw_parts(table.Table.as_ptr(), table.NumEntries as usize) };

        let mut interfaces = Vec::new();
        let mut total_rx = 0u64;
        let mut total_tx = 0u64;
        for row in rows {
            if row.Type == IF_TYPE_SOFTWARE_LOOPBACK || row.Type == IF_TYPE_TUNNEL {
                continue;
            }
            if row.OperStatus != IfOperStatusUp {
                continue;
            }
            let flags = row.InterfaceAndOperStatusFlags._bitfield;
            // Filter interfaces mirror traffic of the underlying NIC and would
            // double-count every packet if included.
            if flags & FLAG_FILTER_INTERFACE != 0 {
                continue;
            }
            // Skip virtual miniports without a hardware/endpoint connector
            // unless they have already carried traffic.
            if flags & FLAG_CONNECTOR_PRESENT == 0 && row.InOctets == 0 && row.OutOctets == 0 {
                continue;
            }
            let name = from_wide(&row.Alias);
            let description = from_wide(&row.Description);
            total_rx = total_rx.saturating_add(row.InOctets);
            total_tx = total_tx.saturating_add(row.OutOctets);
            interfaces.push(InterfaceStats {
                name: if name.is_empty() {
                    format!("if{}", row.InterfaceIndex)
                } else {
                    name
                },
                description,
                is_up: true,
                rx_bytes: row.InOctets,
                tx_bytes: row.OutOctets,
                link_speed_bps: row.ReceiveLinkSpeed.max(row.TransmitLinkSpeed),
            });
        }

        // SAFETY: `table_ptr` came from GetIfTable2 and has not been freed.
        unsafe { FreeMibTable(table_ptr.cast()) };

        interfaces.sort_by_key(|a| a.name.to_lowercase());

        let now = Instant::now();
        let (rx_rate, tx_rate) = match self.previous {
            Some((previous_at, previous_rx, previous_tx)) => {
                let elapsed = now.duration_since(previous_at).as_secs_f64();
                if elapsed > 0.0 {
                    (
                        total_rx.saturating_sub(previous_rx) as f64 / elapsed,
                        total_tx.saturating_sub(previous_tx) as f64 / elapsed,
                    )
                } else {
                    (0.0, 0.0)
                }
            }
            None => (0.0, 0.0),
        };
        self.previous = Some((now, total_rx, total_tx));

        Ok(NetworkStats {
            interfaces,
            rx_bytes_per_sec: rx_rate,
            tx_bytes_per_sec: tx_rate,
            total_rx_bytes: total_rx,
            total_tx_bytes: total_tx,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;
    use std::time::Duration;

    #[test]
    fn excludes_loopback_and_produces_finite_rates() {
        let mut collector = WindowsNetworkCollector::new();
        let first = collector.collect().expect("first network sample");
        sleep(Duration::from_millis(120));
        let second = collector.collect().expect("second network sample");

        for interface in &second.interfaces {
            assert!(!interface.name.to_lowercase().contains("loopback"));
            assert!(interface.is_up);
        }
        assert!(second.rx_bytes_per_sec.is_finite());
        assert!(second.tx_bytes_per_sec.is_finite());
        assert!(second.rx_bytes_per_sec >= 0.0);
        assert!(second.tx_bytes_per_sec >= 0.0);
        assert!(second.total_rx_bytes >= first.total_rx_bytes.saturating_sub(1));
    }
}
