# Two inert launchers. Simulating removal of the base must also name the client.
Name: tm-preview-base
Version: 1.0
Release: 1
Summary: Task Manager simulation fixture
License: MIT
BuildArch: noarch

%description
An inert desktop entry used by the PackageKit integration test.

%package -n tm-preview-client
Summary: Dependent Task Manager simulation fixture
Requires: tm-preview-base = 1.0-1

%description -n tm-preview-client
An inert launcher requiring the base fixture.

%install
mkdir -p %{buildroot}/usr/share/applications
for part in base client; do
    cat > %{buildroot}/usr/share/applications/tm-preview-$part.desktop <<DESKTOP
[Desktop Entry]
Type=Application
Name=Preview $part
Exec=/usr/bin/true
DESKTOP
done

%files
/usr/share/applications/tm-preview-base.desktop

%files -n tm-preview-client
/usr/share/applications/tm-preview-client.desktop
