# Index of `src/`

User-exposed code: the server binaries and the root `open-shen` crate, one folder per crate.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `docker-compose.yml`: The all-in-one `open-shen` binary in one container built from the
  checkout, the example config mounted, SQLite in the `data` volume, ports 8080 and 22102/udp.
  - [ ] **In-game:** `OPEN_SHEN_PACK=<pack> docker compose -f src/docker-compose.yml up --build`,
    point the patched client at `http://127.0.0.1:8080` and log in; the avatar spawns.
