# Build only. The runtime packages use the desktop's graphics and media stack.
FROM debian:bullseye-slim
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    ca-certificates curl g++ make pkg-config libgstreamer-plugins-base1.0-dev \
    libgstreamer1.0-dev libxkbcommon-dev libwayland-dev python3 rpm xz-utils cpio \
    desktop-file-utils dbus-x11 gnome-keyring fonts-dejavu-core fontconfig \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --create-home builder
USER builder
ENV PATH="/home/builder/.cargo/bin:${PATH}"
ARG RUST_VERSION=1.101.0
RUN curl --proto '=https' --tlsv1.2 -fsSLo /tmp/install-rust https://sh.rustup.rs \
    && sh /tmp/install-rust -y --profile minimal --default-toolchain "$RUST_VERSION"
WORKDIR /home/builder/project
COPY --chown=builder:builder LICENSE ./
COPY --chown=builder:builder Docs/Windows/licenses/ Docs/Windows/licenses/
COPY --chown=builder:builder Linux/ Linux/
WORKDIR /home/builder/project/Linux
RUN desktop-file-validate packaging/matterflow.desktop && ./package.sh
