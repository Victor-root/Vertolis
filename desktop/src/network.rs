//! Lets the devices of the local network reach the apps, as if they ran on this computer.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::net::TcpListener;

use crate::agent::Agent;
use crate::relay::Relay;

/// An app must not answer in the place of adb to the programs of this computer.
const REFUSED: [u16; 2] = [5037, 58526];
const MOST_PORTS: usize = 100;
const PATIENCE: Duration = Duration::from_secs(30);

/// The ports of this computer that lead to an app.
#[derive(Default)]
pub struct SharedPorts(HashMap<u16, Relay>);

impl SharedPorts {
    /// Opens the ports that apps started to listen on, and closes the others.
    pub async fn follow(&mut self, wanted: &[u16], agent: &Agent) {
        self.0.retain(|port, _| {
            let is_kept = wanted.contains(port);
            if !is_kept {
                log::info!("port {port} is closed");
            }
            is_kept
        });
        for port in wanted {
            if self.0.contains_key(port) || REFUSED.contains(port) || self.0.len() >= MOST_PORTS {
                continue;
            }
            match TcpListener::bind((Ipv4Addr::UNSPECIFIED, *port)).await {
                Ok(listener) => {
                    log::info!("port {port} leads to Android");
                    self.0
                        .insert(*port, Relay::start(listener, agent.clone(), *port, PATIENCE));
                }
                Err(e) => log::warn!("port {port} cannot lead to Android: {e}"),
            }
        }
    }
}
