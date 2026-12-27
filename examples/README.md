# Examples

Three small apps that use EasyDB the way a real site would: visitors talk to the app, and only the app's server talks to EasyDB, with a key that can do no more than it needs.

| App | Shows | Its key can |
| --- | --- | --- |
| `agency-site` | Portfolio content and a contact form | Read projects, add leads. It cannot read leads |
| `restaurant-booking` | A menu, and bookings that can never clash | Read dishes, read and add bookings |
| `gym-members` | A staff tool: members, dues, renewals saved together with payments | Read, add and change members, read and add payments |

## Run them

Start EasyDB in its own folder. If you have no admin key, run `easydb keys create examples --admin` there. Then here:

```sh
npm install
EASYDB_ADMIN_KEY=edb_... npm run setup
npm run agency-site          # http://127.0.0.1:3001
npm run restaurant-booking   # http://127.0.0.1:3002
npm run gym-members          # http://127.0.0.1:3003, password in .env
```

If `easydb status` shows another API address than `http://127.0.0.1:8081`, put `EASYDB_URL=<address>` in front of `npm run setup` as well.

`setup` creates the collections, some sample content and the three keys, and writes them to `.env`. See the leads and bookings arrive in the dashboard.

`npm test` runs all three against a temporary database. Build EasyDB first with `cargo build`.
