# safeimg in a container: one static binary on an empty image (about 1 MB).
# The release workflow downloads the checksummed release binary into the build context as ./safeimg-linux-x86_64.
#   docker run --rm -v "$PWD":/work -w /work ghcr.io/babang1da/safeimg photo.jpg -o clean.png
FROM scratch
LABEL org.opencontainers.image.source="https://github.com/babang1da/safeimg" \
      org.opencontainers.image.description="safeimg: untrusted images in, clean images out. One static binary, memory-safe parsers, written in Rattle" \
      org.opencontainers.image.licenses="MIT" \
      io.modelcontextprotocol.server.name="io.github.babang1da/safeimg"
COPY safeimg-linux-x86_64 /safeimg
WORKDIR /work
ENTRYPOINT ["/safeimg"]
CMD ["--help"]
