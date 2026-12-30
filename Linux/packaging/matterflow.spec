Name: matterflow
Version: %{mf_version}
Release: 1
Summary: Native Mattermost desktop client
License: MIT AND MPL-1.1
URL: https://github.com/Bedmah/MatterFlow
ExclusiveArch: x86_64
Requires: ca-certificates, fontconfig, dejavu-sans-fonts, xdg-utils, xdg-desktop-portal
Requires: libxkbcommon, libxkbcommon-x11, libX11, libXcursor, libXi, libXrandr, libwayland-client
Requires: libglvnd-glx, libglvnd-egl, gstreamer1-plugins-base, gstreamer1-plugins-good
Requires: libwayland-egl, pango
# The GA Mesa on Fedora 33 aborts on X11 during GLX context creation.
Requires: mesa-libGL%{?_isa} >= 20.3.5, mesa-libEGL%{?_isa} >= 20.3.5
Requires: mesa-dri-drivers%{?_isa} >= 20.3.5
Recommends: gnome-keyring, xdg-desktop-portal-gtk
Recommends: google-noto-emoji-color-fonts, google-noto-sans-cjk-ttc-fonts, google-noto-sans-devanagari-fonts
%description
MatterFlow desktop client for Mattermost, with Linux desktop integration.
%install
mkdir -p "%{buildroot}"
cp -a "%{_topdir}/payload/usr" "%{buildroot}/"
%files
/usr/bin/matterflow
/usr/share/applications/matterflow.desktop
/usr/share/icons/hicolor/256x256/apps/matterflow.png
%doc /usr/share/doc/matterflow
