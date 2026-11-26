Screenshot App Icon Pack (macOS & Windows)
==========================================

所有图标均已基于无背景纯相机主体的版本精准裁切并抠除背景为透明通道（RGBA PNG），同时针对 macOS 与 Windows 的视觉规范分别调整了安全边距与比例。

1. macOS/
   - AppIcon.icns          : 已生成的 macOS 多分辨率应用图标文件，可直接拖入工程使用。
   - AppIcon_1024x1024.png : 1024x1024 高清透明底母版（已按 macOS 视觉规范留出约 18% 安全边距）。
   - AppIcon.iconset/      : 标准 Apple 图标集目录，包含全套 @1x / @2x 规格：
       * icon_16x16.png (16x16)
       * icon_16x16@2x.png (32x32)
       * icon_32x32.png (32x32)
       * icon_32x32@2x.png (64x64)
       * icon_128x128.png (128x128)
       * icon_128x128@2x.png (256x256)
       * icon_256x256.png (256x256)
       * icon_256x256@2x.png (512x512)
       * icon_512x512.png (512x512)
       * icon_512x512@2x.png (1024x1024)
     （如需在 macOS 终端自行重新编译，可运行：iconutil -c icns AppIcon.iconset）

2. Windows/
   - app_icon.ico          : 多分辨率 Windows 图标文件（内嵌 16, 24, 32, 48, 64, 128, 256 px 规格），可直接用于 Visual Studio / Electron / Tauri / C# / C++ 打包。
   - png/                  : 包含 16x16、20x20、24x24、32x32、40x40、48x48、64x64、96x96、128x128、256x256 px 的独立透明背景 PNG 文件（覆盖高 DPI 缩放所需规格）。
