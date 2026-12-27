# Runs a binary that was compiled before (see .github/workflows/image.yml), so
# nothing is compiled here or on the server that hosts it.
#
#   cargo build --release && docker build -t adventure-sheets .
#
# Holds only the binary: no secrets and no game data.
FROM gcr.io/distroless/cc-debian13:nonroot
LABEL org.opencontainers.image.source="https://github.com/webstriiix/backend_adventure_sheet" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
COPY target/release/adventure_sheets /adventure_sheets
# A server on the internet is closed unless its owner opens it.
ENV ENABLE_SIGNUP=false REQUIRE_LOGIN=true
EXPOSE 8080
ENTRYPOINT ["/adventure_sheets"]
