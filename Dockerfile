# syntax=docker/dockerfile:1

FROM scratch AS model-base

# Keep these pinned artifacts in sync with src/text_search/download.rs and the
# release workflow. Registry compression and content-addressing make these
# layers reusable until the model revision changes.
ADD --checksum=sha256:612923381c76ec5a9bed335d1c48827e3f2e506ac31b044b63b2031fadee6a0b \
    https://huggingface.co/google/siglip2-base-patch16-224/resolve/75de2d55ec2d0b4efc50b3e9ad70dba96a7b2fa2/model.safetensors \
    /opt/pixhelf/models/siglip2-base-patch16-224/model.safetensors
ADD --checksum=sha256:cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322 \
    https://huggingface.co/google/siglip2-base-patch16-224/resolve/75de2d55ec2d0b4efc50b3e9ad70dba96a7b2fa2/tokenizer.json \
    /opt/pixhelf/models/siglip2-base-patch16-224/tokenizer.json

FROM model-base

ARG TARGETARCH
ARG VERSION
ARG REVISION
ARG SOURCE_URL

LABEL org.opencontainers.image.title="Pixhelf" \
      org.opencontainers.image.description="Self-hosted photo and video gallery" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.source="${SOURCE_URL}"

ENV PIXHELF_TEXT_SEARCH_MODEL=/opt/pixhelf/models/siglip2-base-patch16-224
COPY --chmod=0755 dist/pixhelf-${TARGETARCH}-linux /pixhelf

WORKDIR /data
EXPOSE 3002

ENTRYPOINT ["/pixhelf"]
