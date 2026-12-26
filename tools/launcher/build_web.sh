# Sourced from the platform packagers. Keep the dependency licenses until packaging finishes.
mkdir -p target/installer
# Build from tracked inputs in a fresh directory. Local public/ folders can
# contain additional personal material that Vite would otherwise copy verbatim.
stage=$(mktemp -d "$PWD/target/installer/web-XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
git ls-files -z clients/browser clients/desktop/src/console/flight-guide.txt crates/sim-input/browser.rs crates/sim-input/src/flight.rs rust-toolchain.toml | tar -cf - --null -T - | tar -xf - -C "$stage"
# Stage only the solver, its matching glue and the two notices consumed by Vite.
bash crates/elemental/build-solver.sh
cp --parents target/franken-lab/dist/carpet_franken{.js,_bg.wasm} \
  target/franken-lab/vendor/{frankensim,asupersync}/LICENSE "$stage/"
client="$stage/clients/browser"
pnpm --dir "$client" install --frozen-lockfile
pnpm --dir "$client" exec vite build --mode original --outDir "$PWD/target/release/web" --emptyOutDir --sourcemap false
