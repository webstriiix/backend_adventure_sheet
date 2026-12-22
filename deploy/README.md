# A private server on Render and Neon

GitHub Actions compiles the server on every push to `main` and publishes it as
`ghcr.io/webstriiix/backend_adventure_sheet` ([image.yml](../.github/workflows/image.yml)).
Render downloads that image, so nothing is compiled there. The database is on Neon.

In the image, signup is closed and the compendium needs a login. The account
comes along with the copied database.

## Set up

1. **Neon**: create a project with Postgres 18 (or the version of your local
   database, if that is newer) in the region closest to you. Under *Connect*,
   turn off *Connection pooling* and copy the address. Migrations need a direct
   connection.
2. **Copy the database**, before the server is online:

   ```bash
   deploy/copy-database.sh
   ```

   It only reads the local database. It asks for the Neon address and for the
   email and password of your account on the new server.
3. **Render**: choose
   *New > Web Service > Existing Image* in the
   [dashboard](https://dashboard.render.com) and fill in:

   | Field | Value |
   |---|---|
   | Image URL | `ghcr.io/webstriiix/backend_adventure_sheet:latest` (public, needs no credential) |
   | Region | the region of the Neon project, such as Singapore. It cannot be changed later, and a server far from its database is slow. |
   | Plan | Free |
   | `DATABASE_URL` | the same Neon address |
   | `JWT_SECRET` | *Generate*, or the output of `openssl rand -base64 48`. Not the local one. |
   | Health check path (*Advanced*) | `/api/v1/check_health` |

   This way needs no payment card. With a card on file,
   [the deploy link](https://render.com/deploy?repo=https://github.com/webstriiix/backend_adventure_sheet)
   fills in everything except `DATABASE_URL` from [render.yaml](../render.yaml).

   Changing `sslmode=require` to `sslmode=verify-full` in the address also checks
   that the server on the other side really is Neon.
4. **Automatic updates** (optional): copy the *Deploy Hook* address from the
   Render settings into a repository secret named `RENDER_DEPLOY_HOOK`.

`ADMIN_TOKEN` can stay unset. Importing over the internet is then impossible.

## Good to know

- Render stops a free server after 15 minutes without requests. The next
  request takes about a minute.
- Both free plans include 5 GB of traffic a month. The CLI downloads about 7 MB
  of compendium at every start before compression.
- The local and the online database are separate after the copy.
