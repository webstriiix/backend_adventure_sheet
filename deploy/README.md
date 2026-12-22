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
3. **Render**: open
   [the deploy link](https://render.com/deploy?repo=https://github.com/webstriiix/backend_adventure_sheet)
   and paste the same Neon address as `DATABASE_URL`. Everything else comes from
   [render.yaml](../render.yaml), including a new random `JWT_SECRET`. The image is
   public and holds no secrets or game data, so Render needs no GitHub token.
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
