# Self-hosting

## The simple setup

Run EasyDB on the same machine as your website and leave the default address, `127.0.0.1`. Nothing outside the machine can reach it, and you need no HTTPS for EasyDB.

To open the dashboard from your own computer, use an SSH tunnel:

```sh
ssh -L 8080:127.0.0.1:8080 you@your-server
```

Then visit <http://127.0.0.1:8080>.

## Keep it running with systemd

Create `/etc/systemd/system/easydb.service`. Change the user and paths to yours.

```ini
[Unit]
Description=EasyDB
After=network.target

[Service]
User=easydb
WorkingDirectory=/var/lib/easydb
ExecStart=/usr/local/bin/easydb start
Restart=on-failure
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/var/lib/easydb

[Install]
WantedBy=multi-user.target
```

Run `easydb init` once in that folder as that user, then `systemctl enable --now easydb`.

## If another machine must connect

Put a reverse proxy with HTTPS in front of the API. With Caddy:

```text
db.example.com {
    reverse_proxy 127.0.0.1:8081
}
```

Do not publish port 8080. Limit who can reach the proxy with a firewall where possible.

Avoid `--host 0.0.0.0` without HTTPS: keys and data would cross the network in plain text.

## Settings

`easydb.json`, read at start:

| Setting | Default | Meaning |
| --- | --- | --- |
| `dataDir` | `easydb-data` | Where data lives, relative to this file |
| `host` | `127.0.0.1` | Address to listen on |
| `apiPort`, `dashboardPort` | 8081, 8080 | |
| `cacheMb` | 64 | Memory for recently used data |
| `maxBodyMb` | 5 | Largest request |
| `maxRows` | 1000 | Most records in one answer |
| `queryTimeoutMs` | 10000 | When slow reads are stopped |
| `rateLimitPerMinute` | 6000 | Per key |
| `allowedOrigins` | none | Websites whose pages may call the API |

The last two can also be changed in the dashboard while EasyDB runs.

## Backups

```sh
easydb backup /backups/shop-$(date +%F).easydb
easydb restore /backups/shop-2026-12-27.easydb
```

Both work while EasyDB runs. Schedule the first with cron and copy the files to another machine. EasyDB does not schedule backups itself. A backup does not contain API keys.

Restoring checks the whole file first and keeps the current data as a new backup. Practise a restore before you need one.

## Watching it

- `GET /health` answers `{"status":"ok"}` without a key while the server runs.
- `easydb status` exits with an error if EasyDB is not running or a disk problem stopped writes.
- `easydb check` reads everything and reports damage.
