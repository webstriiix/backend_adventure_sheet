#!/usr/bin/env bash
# Copies the local database, characters included, into an empty database on
# another server, then gives the account a new email and password there.
#
# The local database is only read. Asks for the address and the password, so
# neither ends up in the shell history.
#
#   deploy/copy-database.sh
#
# Settings: DB_CONTAINER (db), DB_USER (user), DB_NAME (adventure_sheet_DB),
# ACCOUNT (test@gmail.com, the account that gets the new login).
set -euo pipefail
cd "$(dirname "$0")/.."

container="${DB_CONTAINER:-db}"
user="${DB_USER:-user}"
name="${DB_NAME:-adventure_sheet_DB}"
account="${ACCOUNT:-test@gmail.com}"

die() { echo "$*" >&2; exit 1; }

docker exec "$container" pg_isready -q -U "$user" -d "$name" ||
  die "The local database is not running. Start it with: docker start $container"

read -rsp "Address of the new database (hidden): " TARGET_URL; echo
[[ "$TARGET_URL" == postgres*://* ]] || die "That is not a postgresql:// address."
[[ "$TARGET_URL" != *-pooler.* ]] || die "That is the pooled address. Turn off connection pooling in Neon and copy it again."
read -rp "Email for logging in to the new server: " email
read -rsp "New password (at least 8 characters, hidden): " password; echo
read -rsp "Same password again: " again; echo
[ "$password" = "$again" ] || die "The passwords are not the same. Nothing was copied."
[ "${#password}" -ge 8 ] || die "The password is too short. Nothing was copied."
[[ "$email" == ?*@?*.?* ]] || die "That is not an email address. Nothing was copied."
export TARGET_URL

# psql runs in the container, so its version always matches the dump. The
# address goes in through the environment, not the command line.
target() { docker exec -i -e TARGET_URL "$container" sh -c 'psql "$TARGET_URL" -qXAt -v ON_ERROR_STOP=1 "$@"' sh "$@"; }
count() { echo "SELECT (SELECT count(*) FROM characters) || ' characters, ' || (SELECT count(*) FROM spells) || ' spells, ' || (SELECT count(*) FROM items) || ' items'"; }

tables="$(target -c "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'")"
[ "$tables" = 0 ] || die "The new database is not empty. Nothing was copied."

echo "Building the tool that sets the password..."
cargo build --quiet --release

echo "Copying..."
# One transaction: a copy that fails halfway leaves the new database empty.
docker exec "$container" pg_dump -U "$user" --no-owner --no-privileges \
  --exclude-schema=_sqlx_test "$name" | target --single-transaction >/dev/null

printf '%s\n' "$password" |
  DATABASE_URL="$TARGET_URL" ./target/release/adventure_sheets set-login "$account" "$email" ||
  die "The data was copied, but the login was not changed. Empty the new database and run this again."

echo "Here:  $(docker exec "$container" psql -U "$user" -d "$name" -qXAt -c "$(count)")"
echo "There: $(target -c "$(count)")"
echo "Done. Log in to the new server with $email."
