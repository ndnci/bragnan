// Copyright 2019-2023 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT
//
// Changed for Bragnan: zbus 6 has no blocking connection.

#[cfg(feature = "semver")]
use crate::semver_compat::semver_compat_string;

use crate::{SingleInstanceCallback, manage_instance_lock};
use tauri::{
    AppHandle, Resource, Runtime,
    async_runtime::block_on,
    plugin::{self, TauriPlugin},
};
use zbus::{Connection, connection, interface, names::WellKnownName};

/// Owns the D-Bus name, released when the app exits (see [`crate::destroy`]).
struct InstanceLock {
    connection: Connection,
    name: String,
}

impl Resource for InstanceLock {}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let (connection, name) = (self.connection.clone(), std::mem::take(&mut self.name));
        // On a thread of its own: this one may already be waiting for something of the runtime.
        let _ = std::thread::spawn(move || {
            if let Ok(name) = WellKnownName::try_from(name) {
                let _ = block_on(connection.release_name(name));
            }
        })
        .join();
    }
}

struct SingleInstanceDBus<R: Runtime> {
    callback: Box<SingleInstanceCallback<R>>,
    app_handle: AppHandle<R>,
}

#[interface(name = "org.SingleInstance.DBus")]
impl<R: Runtime> SingleInstanceDBus<R> {
    fn execute_callback(&mut self, argv: Vec<String>, cwd: String) {
        (self.callback)(&self.app_handle, argv, cwd);
    }
}

pub fn init<R: Runtime>(
    callback: Box<SingleInstanceCallback<R>>,
    dbus_id: Option<String>,
) -> TauriPlugin<R> {
    plugin::Builder::new("single-instance")
        .setup(move |app, _api| {
            let mut dbus_name = dbus_id.unwrap_or_else(|| app.config().identifier.clone());
            dbus_name.push_str(".SingleInstance");

            #[cfg(feature = "semver")]
            {
                dbus_name.push('_');
                dbus_name.push_str(semver_compat_string(&app.package_info().version).as_str());
            }

            let mut dbus_path = dbus_name.replace('.', "/").replace('-', "_");
            if !dbus_path.starts_with('/') {
                dbus_path = format!("/{dbus_path}");
            }

            let single_instance_dbus = SingleInstanceDBus {
                callback,
                app_handle: app.clone(),
            };

            let connected = block_on(
                connection::Builder::session()
                    .name(dbus_name.as_str())
                    .replace_existing_names(false)
                    .allow_name_replacements(false)
                    .serve_at(dbus_path.as_str(), single_instance_dbus)
                    .build(),
            );
            match connected {
                Ok(connection) => {
                    manage_instance_lock(
                        app,
                        InstanceLock {
                            connection,
                            name: dbus_name,
                        },
                    );
                }
                Err(zbus::Error::NameTaken) => {
                    let args = std::env::args_os()
                        .map(|arg| arg.to_string_lossy().into_owned())
                        .collect::<Vec<String>>();
                    let folder = std::env::current_dir().unwrap_or_default();
                    block_on(async {
                        Connection::session()
                            .await?
                            .call_method(
                                Some(dbus_name.as_str()),
                                dbus_path.as_str(),
                                Some("org.SingleInstance.DBus"),
                                "ExecuteCallback",
                                &(args, folder.to_string_lossy().as_ref()),
                            )
                            .await
                    })
                    .map_err(|error| {
                        format!("failed to forward arguments to the running instance: {error}")
                    })?;
                    // Exit successfully only after the primary accepted the arguments.
                    app.cleanup_before_exit();
                    std::process::exit(0);
                }
                Err(error) => {
                    // Without a session bus there is no way to find other instances.
                    tracing::warn!(
                        "single-instance: D-Bus session bus unavailable, launching normally: {error}"
                    );
                    return Ok(());
                }
            }

            Ok(())
        })
        .build()
}
