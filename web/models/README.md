# 3D models

The fleet models (aircraft, helicopters, ships, buoys, transit, rockets
and others) come from [God's Eye View](https://github.com/bilawalsidhu/gods-eye-view)
at commit 8b12d48ed26605bc4a54567cd07ef6cba63ec2de, Copyright 2026 Bilawal Sidhu, under the MIT
license in LICENSE-GEV.txt. catalog.json and types.json are copied
unchanged from the same place.

They were unpacked from their compressed GLB files into the plain
.gmesh format by tools/convert_models.mjs, in the GitHub workflow
"Unpack GEV models". No shapes were changed. REPORT.txt lists each one.
The ISS (NASA, public domain) and Tiangong models unpacked too but are
not included: this app has no space-station close-up to draw them in.
