<< Packages: clpp.toml declares geometry (a folder); clpp-boot install wrote
<< clpp_packages/geometry.path; `pkg:` links find it from any file below.
link "pkg:geometry/area.clp" as Area

Area.Rect r = Area.Rect { W = 3.0, H = 4.0 }
post(r.Area())
post(Area.Circle(2.0))
