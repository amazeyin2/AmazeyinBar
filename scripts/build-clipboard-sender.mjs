import { execFileSync } from "node:child_process";
import { openSync, readSync, writeSync, closeSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("../", import.meta.url)));
execFileSync("dotnet", ["publish", "clients/windows/ClipboardSender.csproj",
  "-c", "Release", "-o", "dist/windows", ...process.argv.slice(2)], { stdio: "inherit" });

// Some cross-platform .NET 6 hosts retain the console subsystem despite WinExe.
const fd = openSync("dist/windows/ClipboardSender.exe", "r+");
try {
  const header = Buffer.alloc(4096);
  const size = readSync(fd, header, 0, header.length, 0);
  const pe = header.readUInt32LE(60);
  const subsystem = pe + 24 + 68;
  if (subsystem + 2 > size || header.readUInt32LE(pe) !== 0x4550 ||
      header.readUInt16LE(pe + 24) !== 0x20b) throw Error("Expected PE32+ app host");
  if (header.readUInt16LE(subsystem) === 3) {
    header.writeUInt16LE(2, subsystem);
    writeSync(fd, header, subsystem, 2, subsystem);
  }
  if (readSync(fd, header, 0, 2, subsystem) !== 2 || header.readUInt16LE(0) !== 2)
    throw Error("Expected Windows GUI subsystem");
} finally {
  closeSync(fd);
}
