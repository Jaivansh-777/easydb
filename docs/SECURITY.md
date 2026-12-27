# Running EasyDB safely

## The one rule

**Never put an API key inside a web page or a mobile app.** Anyone can read it there.

```text
Visitor ──> your website's server ──> EasyDB
            checks the input          checks the key's rights
            holds the key
```

Visitors talk to your server. Your server decides what they may do, and is the only one that talks to EasyDB. All three [examples](../examples/README.md) work this way.

## Give each app its own key

```sh
easydb keys create contact-form --allow leads:create
easydb keys create shop --allow products:read --allow orders:create,read
```

A contact form with the first key can add leads and nothing else. If its server is ever broken into, the attacker cannot read the leads already saved.

| Right | Allows |
| --- | --- |
| `read` | See records and count them |
| `create` | Add records |
| `update` | Change a record by id. Changing by filter also needs `read` |
| `delete` | Delete a record by id. Deleting by filter also needs `read` |

`*` stands for every collection. Only admin keys can manage collections, keys, settings and backups.

A key also sees the schema of its collections, but the number of records only with `read`. One thing a `create` key can learn: if a field is unique, adding a value that exists is refused. Leave `unique` off if that is a secret.

Revoke a key in the dashboard or with `easydb keys revoke <id>`. It stops working at once.

## What EasyDB does

- Stores only a SHA-256 hash of each key. A key has 192 random bits and is shown once.
- Checks rights on the server for every request.
- Refuses admin keys that arrive from a web page.
- Blocks browsers on other sites unless you allow their address in Settings.
- Limits requests per key, wrong keys per address, request size and how long a read may take.
- Sends parameters as values, never as query text.
- Hides internal errors from callers and writes them to the log.
- Records changes to keys, collections, settings and backups with time and name.
- Lets `easydb open` sign you in with a link that works once and only for a minute. Only a program that can read your private files can make one.
- Protects the dashboard with a session cookie that scripts cannot read, and a content security policy.

## What you must do

- **Keep it private.** By default only programs on the same machine can connect. Leave it like that if you can.
- **Use HTTPS** if it must be reachable from elsewhere: EasyDB itself speaks plain HTTP. See [self-hosting](SELF_HOSTING.md).
- **Protect the machine.** The data file, backups and `server.log` are not encrypted. Anyone who can read `easydb-data` can read your data, and `server.json` in it gives full access while EasyDB runs. On Linux and macOS, EasyDB makes the folder and every backup file readable by your user only. A copy you make yourself may not be.
- **Check visitor input** in your app, and limit how often a form can be sent.
- **Protect backups** like the database itself.

## If a public page must call EasyDB directly

It is possible for data that is public anyway, such as a product list. Create a key that only has `read` on that one collection, then add your site under Settings. Treat this key as public: anyone can use it from anywhere, because only browsers respect the site list. Every visitor also shares its rate limit.

## Not covered yet

No outside security review, no encryption of files, no two-step sign-in and no separate dashboard users. The [security model](architecture/SECURITY_MODEL.md) lists every known limitation and what each protection is tested by.
