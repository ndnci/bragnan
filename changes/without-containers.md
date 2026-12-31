### Without Docker, and without containers

- **Bragnan installs as services of your machine** with `--engine none`: nothing to install first, not even PostgreSQL. Updates, backups and settings
  work the same, from the app, and so does going back to the version of a backup. It suits a small machine of its own, such as a Proxmox container.
  ([Without containers](https://github.com/ndnci/bragnan/blob/main/docs/operations/without-containers.md))
- What has to be kept apart from your machine, the programs of your assistant and its browser, still runs in containers, with Podman. Without it, they stay off.
