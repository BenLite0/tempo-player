# Build:  docker build -t tempo-relay relay/
# Run:    docker run -p 8080:8080 tempo-relay
FROM rust:1-slim AS build
WORKDIR /src
COPY . .
RUN cargo build --release

FROM debian:stable-slim
COPY --from=build /src/target/release/tempo-relay /usr/local/bin/tempo-relay
ENV PORT=8080
EXPOSE 8080
CMD ["tempo-relay"]
