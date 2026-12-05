// Keep software rendering as the deterministic default while allowing a local
// physical-WebGL acceptance run for backend compatibility checks.
export async function launchBrowser(chromium) {
  const backend = process.env.RYSMO_WEBGL_BACKEND || "swiftshader";
  const args = {
    swiftshader: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--disable-dev-shm-usage"],
    "angle-gl": ["--enable-gpu", "--use-gl=angle", "--use-angle=gl", "--disable-dev-shm-usage"],
  }[backend];
  if (!args) throw new Error(`Unsupported RYSMO_WEBGL_BACKEND: ${backend}`);
  return chromium.launch({
    headless: true,
    executablePath: process.env.RYSMO_CHROMIUM_EXECUTABLE,
    args,
  });
}
