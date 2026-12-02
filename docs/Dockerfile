FROM alpine:3.20 AS build
ARG MDBOOK_VERSION=0.4.40
ADD https://github.com/rust-lang/mdBook/releases/download/v${MDBOOK_VERSION}/mdbook-v${MDBOOK_VERSION}-x86_64-unknown-linux-musl.tar.gz /tmp/mdbook.tgz
RUN tar -xzf /tmp/mdbook.tgz -C /usr/local/bin
WORKDIR /docs
COPY . .
RUN mdbook build

FROM scratch
COPY --from=build /docs/book /
