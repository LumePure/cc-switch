import { spawn } from "node:child_process";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDirectory = path.dirname(fileURLToPath(import.meta.url));
const projectRoot = path.resolve(scriptDirectory, "..");
const devHome = path.join(projectRoot, ".dev-home");
const skillsDirectory = path.join(devHome, ".agents", "skills");
const appConfigDirectory = path.join(devHome, ".cc-switch");
const hermesHome = path.join(devHome, ".hermes");
const xdgDataHome = path.join(devHome, ".local", "share");
const opencodeDataDirectory = path.join(xdgDataHome, "opencode");
const opencodeDatabase = path.join(opencodeDataDirectory, "opencode.db");
const codexSqliteHome = path.join(devHome, ".codex");
const tauriConfig = path.join(projectRoot, "src-tauri", "tauri.dev.conf.json");

await Promise.all([
  mkdir(skillsDirectory, { recursive: true }),
  mkdir(appConfigDirectory, { recursive: true }),
  mkdir(hermesHome, { recursive: true }),
  mkdir(opencodeDataDirectory, { recursive: true }),
  mkdir(codexSqliteHome, { recursive: true }),
]);

const paths = {
  devHome,
  skillsDirectory,
  appConfigDirectory,
  hermesHome,
  xdgDataHome,
  opencodeDatabase,
  codexSqliteHome,
  tauriConfig,
};

if (process.argv.includes("--print-paths")) {
  console.log(JSON.stringify(paths, null, 2));
  process.exit(0);
}

const environment = {
  ...process.env,
  CC_SWITCH_TEST_HOME: devHome,
  HERMES_HOME: hermesHome,
  XDG_DATA_HOME: xdgDataHome,
  OPENCODE_DB: opencodeDatabase,
  CODEX_SQLITE_HOME: codexSqliteHome,
};

// The checked-in 1.95 toolchain is unavailable on the current Windows host.
// Keep this override process-local so the user's global Rust setup is unchanged.
if (process.platform === "win32" && !environment.RUSTUP_TOOLCHAIN) {
  environment.RUSTUP_TOOLCHAIN = "stable";
}

console.log(`[cc-switch] Isolated development home: ${devHome}`);
console.log(`[cc-switch] Isolated Skills directory: ${skillsDirectory}`);

const tauriCli = path.join(
  projectRoot,
  "node_modules",
  "@tauri-apps",
  "cli",
  "tauri.js",
);
const forwardedArguments = process.argv
  .slice(2)
  .filter((argument) => argument !== "--print-paths");
const child = spawn(
  process.execPath,
  [tauriCli, "dev", "--config", tauriConfig, ...forwardedArguments],
  {
    cwd: projectRoot,
    env: environment,
    stdio: "inherit",
  },
);

child.once("error", (error) => {
  console.error(
    `[cc-switch] Failed to start isolated development app: ${error}`,
  );
  process.exitCode = 1;
});

child.once("exit", (code) => {
  process.exitCode = code ?? 1;
});
