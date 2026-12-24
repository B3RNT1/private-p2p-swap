import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { resolve } from "node:path";

const manifestPath = resolve(
  "src-tauri/gen/android/app/src/main/AndroidManifest.xml",
);

if (!existsSync(manifestPath)) {
  console.error(`Android manifest not found at ${manifestPath}`);
  process.exit(1);
}

const permissions = [
  "android.permission.INTERNET",
  "android.permission.ACCESS_NETWORK_STATE",
  "android.permission.ACCESS_WIFI_STATE",
];

let xml = readFileSync(manifestPath, "utf8");
for (const permission of permissions) {
  const tag = `<uses-permission android:name="${permission}" />`;
  if (!xml.includes(permission)) {
    xml = xml.replace(
      /<manifest\b[^>]*>/,
      (open) => `${open}\n    ${tag}`,
    );
  }
}

writeFileSync(manifestPath, xml);
console.log(`ensured Android network permissions in ${manifestPath}`);
