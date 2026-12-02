cask "eqx" do
  version "0.1.1"
  # Updated on release from checksums.txt
  sha256 "REPLACE_WITH_DMG_SHA256"

  url "https://github.com/lazykern/eqx/releases/download/v#{version}/eqx-#{version}-universal.dmg"
  name "eqx"
  desc "System-wide equalizer and audio effects for macOS"
  homepage "https://github.com/lazykern/eqx"

  depends_on macos: ">= :sonoma"

  app "eqx.app"
  binary "#{appdir}/eqx.app/Contents/MacOS/eqx"

  uninstall launchctl: "dev.lazykern.eqx"

  zap trash: [
    "~/.config/eqx",
    "~/Library/LaunchAgents/dev.lazykern.eqx.plist",
    "~/Library/Preferences/dev.lazykern.eqx.plist",
  ]
end
