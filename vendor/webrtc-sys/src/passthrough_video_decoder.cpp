// Added for xove-app in December 2026: vendor/README.md says what.

/*
 * Copyright 2026 LiveKit, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include "livekit/passthrough_video_decoder.h"

#include <algorithm>
#include <cctype>
#include <optional>
#include <string_view>

#include "api/video/video_frame.h"
#include "api/video_codecs/h264_profile_level_id.h"
#include "av1_bitstream.h"
#include "media/base/media_constants.h"
#include "modules/video_coding/codecs/h264/include/h264.h"
#include "modules/video_coding/include/video_error_codes.h"
#include "rtc_base/logging.h"


namespace livekit_ffi {

namespace {

// Identifies a decoder instance in the buffers it emits. A counter, not the
// decoder's address: a new decoder can be allocated where a destroyed one was,
// and the application must still see it as a new stream.
const void* NextStreamId() {
  static std::atomic<uintptr_t> next_id{1};
  return reinterpret_cast<const void*>(next_id.fetch_add(1));
}

}  // namespace

PassthroughVideoDecoder::PassthroughVideoDecoder(
    livekit::EncodedVideoCodec codec)
    : codec_(codec), stream_id_(NextStreamId()) {}

bool PassthroughVideoDecoder::Configure(const Settings& /* settings */) {
  return true;
}

int32_t PassthroughVideoDecoder::Decode(const webrtc::EncodedImage& input_image,
                                        int64_t /* render_time_ms */) {
  if (!callback_) {
    RTC_LOG(LS_ERROR) << "PassthroughVideoDecoder callback is not registered";
    return WEBRTC_VIDEO_CODEC_UNINITIALIZED;
  }
  webrtc::scoped_refptr<webrtc::EncodedImageBufferInterface> payload =
      input_image.GetEncodedData();
  if (!payload || input_image.size() == 0) {
    return WEBRTC_VIDEO_CODEC_ERR_PARAMETER;
  }
  // Share the received buffer when it holds exactly this access unit;
  // otherwise copy the used prefix.
  if (payload->size() != input_image.size()) {
    payload = webrtc::EncodedImageBuffer::Create(input_image.data(),
                                                 input_image.size());
  }

  const bool keyframe =
      input_image._frameType == webrtc::VideoFrameType::kVideoFrameKey;
  // libwebrtc reports a frame size on keyframes only (from the H264/H265 SPS)
  // and never for AV1, and does not reconfigure the decoder when the size
  // changes. Keep the last known size for delta frames.
  if (input_image._encodedWidth > 0 && input_image._encodedHeight > 0) {
    width_ = static_cast<int>(input_image._encodedWidth);
    height_ = static_cast<int>(input_image._encodedHeight);
  } else if (keyframe && codec_ == livekit::EncodedVideoCodec::kAV1) {
    int width = 0;
    int height = 0;
    if (livekit::av1::ParseSequenceHeaderFrameSize(
            payload->data(), payload->size(), &width, &height)) {
      width_ = width;
      height_ = height;
    }
  }

  auto buffer = webrtc::make_ref_counted<livekit::EncodedVideoFrameBuffer>(
      width_, height_, codec_,
      keyframe ? livekit::EncodedFrameType::kKey
               : livekit::EncodedFrameType::kDelta,
      std::move(payload), keyframe_request_flag_);
  buffer->set_stream_position(stream_id_, sequence_number_++);

  webrtc::VideoFrame frame = webrtc::VideoFrame::Builder()
                                 .set_video_frame_buffer(buffer)
                                 .set_rtp_timestamp(input_image.RtpTimestamp())
                                 .set_rotation(input_image.rotation_)
                                 .build();
  callback_->Decoded(frame, std::nullopt, std::nullopt);

  // A request raised through an emitted buffer asks the sender for a
  // keyframe. The frame itself is still delivered.
  return keyframe_request_flag_->exchange(false)
             ? WEBRTC_VIDEO_CODEC_OK_REQUEST_KEYFRAME
             : WEBRTC_VIDEO_CODEC_OK;
}

int32_t PassthroughVideoDecoder::RegisterDecodeCompleteCallback(
    webrtc::DecodedImageCallback* callback) {
  callback_ = callback;
  return WEBRTC_VIDEO_CODEC_OK;
}

int32_t PassthroughVideoDecoder::Release() {
  callback_ = nullptr;
  return WEBRTC_VIDEO_CODEC_OK;
}

webrtc::VideoDecoder::DecoderInfo PassthroughVideoDecoder::GetDecoderInfo()
    const {
  DecoderInfo info;
  info.implementation_name = ImplementationName();
  info.is_hardware_accelerated = false;
  return info;
}

const char* PassthroughVideoDecoder::ImplementationName() const {
  return "LiveKit encoded passthrough";
}

namespace {

bool EqualsIgnoreAsciiCase(std::string_view a, std::string_view b) {
  return a.size() == b.size() &&
         std::equal(a.begin(), a.end(), b.begin(), [](char x, char y) {
           return std::tolower(static_cast<unsigned char>(x)) ==
                  std::tolower(static_cast<unsigned char>(y));
         });
}

std::optional<livekit::EncodedVideoCodec> CodecFromName(std::string_view name) {
  if (EqualsIgnoreAsciiCase(name, "H264"))
    return livekit::EncodedVideoCodec::kH264;
  if (EqualsIgnoreAsciiCase(name, "H265") ||
      EqualsIgnoreAsciiCase(name, "HEVC"))
    return livekit::EncodedVideoCodec::kH265;
  if (EqualsIgnoreAsciiCase(name, "VP8"))
    return livekit::EncodedVideoCodec::kVP8;
  if (EqualsIgnoreAsciiCase(name, "VP9"))
    return livekit::EncodedVideoCodec::kVP9;
  if (EqualsIgnoreAsciiCase(name, "AV1"))
    return livekit::EncodedVideoCodec::kAV1;
  return std::nullopt;
}

}  // namespace

PassthroughVideoDecoderFactory::PassthroughVideoDecoderFactory() {
  // H264: every profile a sender may offer, in both packetization modes. The
  // level is the highest, since a pass-through never runs out of decode
  // capacity (level-asymmetry-allowed lets the sender pick its own).
  for (const char* packetization_mode : {"1", "0"}) {
    for (auto profile : {webrtc::H264Profile::kProfileConstrainedBaseline,
                         webrtc::H264Profile::kProfileBaseline,
                         webrtc::H264Profile::kProfileMain,
                         webrtc::H264Profile::kProfileConstrainedHigh,
                         webrtc::H264Profile::kProfileHigh}) {
      supported_formats_.push_back(webrtc::CreateH264Format(
          profile, webrtc::H264Level::kLevel5_2, packetization_mode));
    }
  }
  supported_formats_.push_back(webrtc::SdpVideoFormat::H265());
  supported_formats_.push_back(webrtc::SdpVideoFormat::VP8());
  supported_formats_.push_back(webrtc::SdpVideoFormat::VP9Profile0());
  supported_formats_.push_back(webrtc::SdpVideoFormat::AV1Profile0());
}

std::vector<webrtc::SdpVideoFormat>
PassthroughVideoDecoderFactory::GetSupportedFormats() const {
  return supported_formats_;
}

webrtc::VideoDecoderFactory::CodecSupport
PassthroughVideoDecoderFactory::QueryCodecSupport(
    const webrtc::SdpVideoFormat& format,
    bool /* reference_scaling */) const {
  CodecSupport support;
  support.is_supported = CodecFromName(format.name).has_value();
  return support;
}

std::unique_ptr<webrtc::VideoDecoder> PassthroughVideoDecoderFactory::Create(
    const webrtc::Environment& /* env */,
    const webrtc::SdpVideoFormat& format) {
  // Matched by codec name only: SDP profile parameters do not constrain a
  // decoder that does not decode.
  auto codec = CodecFromName(format.name);
  if (!codec) {
    return nullptr;
  }
  return std::make_unique<PassthroughVideoDecoder>(*codec);
}


}  // namespace livekit_ffi
