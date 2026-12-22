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
3. **GitHub token for Render**: the image is private. Create a
   [classic token](https://github.com/settings/tokens/new?scopes=read:packages&description=Render)
   with only `read:packages`.
4. **Render**: create a *Web Service* from an *existing image*,
   `ghcr.io/webstriiix/backend_adventure_sheet:latest`, with that token as the
   credential. Pick the same region as Neon and the *Free* plan. Set the health
   check path to `/api/v1/check_health` and these variables:

   | Variable | Value |
   |---|---|
   | `DATABASE_URL` | the Neon address, with `sslmode=verify-full` |
   | `JWT_SECRET` | the output of `openssl rand -base64 48`, not the local one |

5. **Automatic updates** (optional): copy the *Deploy Hook* address from the
   Render settings into a repository secret named `RENDER_DEPLOY_HOOK`.

`ADMIN_TOKEN` can stay unset. Importing over the internet is then impossible.

## Good to know

- Render stops a free server after 15 minutes without requests. The next
  request takes about a minute.
- Both free plans include 5 GB of traffic a month. The CLI downloads about 7 MB
  of compendium at every start before compression.
- The local and the online database are separate after the copy.
