// H.264 through AMD's own interface (AMF), as a few plain functions for amd.rs. Everything returns 0 when it went well, and
// AMD's number for what went wrong otherwise; WAITS is said beside each.
#include <cstdint>
#include <d3d11.h>

#include "components/ColorSpace.h"
#include "components/VideoEncoderVCE.h"
#include "core/Factory.h"

struct Encoder {
  amf::AMFContextPtr context;
  amf::AMFComponentPtr encoder;
  amf::AMFBufferPtr held;  // the frame Rust is reading, until it asks for the next
};

static const int NO_AMD = -1;

static int find_amd(amf::AMFFactory** out) {
  // The driver brings the library. It stays loaded: every encoder uses the same one.
  static amf::AMFFactory* factory = nullptr;
  static const int found = [] {
    HMODULE library = LoadLibraryExW(L"amfrt64.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!library) return NO_AMD;
    auto init = reinterpret_cast<AMFInit_Fn>(GetProcAddress(library, AMF_INIT_FUNCTION_NAME));
    return init ? static_cast<int>(init(AMF_FULL_VERSION, &factory)) : NO_AMD;
  }();
  *out = factory;
  return found;
}

static void set_limit(amf::AMFComponentPtr& encoder, int64_t bits) {
  encoder->SetProperty(AMF_VIDEO_ENCODER_TARGET_BITRATE, static_cast<amf_int64>(bits));
  encoder->SetProperty(AMF_VIDEO_ENCODER_PEAK_BITRATE, static_cast<amf_int64>(bits));
  // A quarter of a second: a busy picture may take a little more, for a moment.
  encoder->SetProperty(AMF_VIDEO_ENCODER_VBV_BUFFER_SIZE, static_cast<amf_int64>(bits / 4));
}

static int prepare(Encoder& e, ID3D11Device* device, int width, int height, int fps, int64_t bits) {
  amf::AMFFactory* factory;
  if (int wrong = find_amd(&factory)) return wrong;
  if (AMF_RESULT r = factory->CreateContext(&e.context)) return r;
  if (AMF_RESULT r = e.context->InitDX11(device)) return r;
  if (AMF_RESULT r = factory->CreateComponent(e.context, AMFVideoEncoderVCE_AVC, &e.encoder)) return r;
  auto& c = e.encoder;
  auto set = [&](const wchar_t* name, int64_t value) { c->SetProperty(name, static_cast<amf_int64>(value)); };
  // The usage comes first: it sets what's usual for everything after it.
  set(AMF_VIDEO_ENCODER_USAGE, AMF_VIDEO_ENCODER_USAGE_ULTRA_LOW_LATENCY);
  c->SetProperty(AMF_VIDEO_ENCODER_LOWLATENCY_MODE, true);
  set(AMF_VIDEO_ENCODER_QUALITY_PRESET, AMF_VIDEO_ENCODER_QUALITY_PRESET_QUALITY);
  set(AMF_VIDEO_ENCODER_PROFILE, AMF_VIDEO_ENCODER_PROFILE_HIGH);
  c->SetProperty(AMF_VIDEO_ENCODER_FRAMESIZE, ::AMFConstructSize(width, height));
  c->SetProperty(AMF_VIDEO_ENCODER_FRAMERATE, ::AMFConstructRate(fps, 1));
  set(AMF_VIDEO_ENCODER_RATE_CONTROL_METHOD, AMF_VIDEO_ENCODER_RATE_CONTROL_METHOD_CBR);
  set_limit(c, bits);
  c->SetProperty(AMF_VIDEO_ENCODER_ENFORCE_HRD, true);
  c->SetProperty(AMF_VIDEO_ENCODER_FILLER_DATA_ENABLE, false);
  // A whole picture is large, so it's sent when someone asks for one, and otherwise once a minute.
  set(AMF_VIDEO_ENCODER_IDR_PERIOD, fps * 60);
  set(AMF_VIDEO_ENCODER_OUTPUT_COLOR_PROFILE, AMF_VIDEO_CONVERTER_COLOR_PROFILE_709);
  set(AMF_VIDEO_ENCODER_OUTPUT_TRANSFER_CHARACTERISTIC, AMF_COLOR_TRANSFER_CHARACTERISTIC_BT709);
  set(AMF_VIDEO_ENCODER_OUTPUT_COLOR_PRIMARIES, AMF_COLOR_PRIMARIES_BT709);
  return c->Init(amf::AMF_SURFACE_NV12, width, height);
}

extern "C" int xove_amf_open(ID3D11Device* device, int width, int height, int fps, int64_t bits, Encoder** out) {
  auto encoder = new Encoder;
  int wrong = prepare(*encoder, device, width, height, fps, bits);
  if (wrong) delete encoder;
  else *out = encoder;
  return wrong;
}

// AMD's numbers begin at 0 for "well", so ours for a frame are below it.
static const int WAITS = -2;

// WAITS: it has enough for now, and didn't take the picture.
extern "C" int xove_amf_send(Encoder* e, ID3D11Texture2D* picture, int64_t time_us, int whole) {
  amf::AMFSurfacePtr surface;
  if (AMF_RESULT r = e->context->CreateSurfaceFromDX11Native(picture, &surface, nullptr)) return r;
  surface->SetPts(time_us * 10);
  if (whole) {
    surface->SetProperty(AMF_VIDEO_ENCODER_FORCE_PICTURE_TYPE, static_cast<amf_int64>(AMF_VIDEO_ENCODER_PICTURE_TYPE_IDR));
    surface->SetProperty(AMF_VIDEO_ENCODER_INSERT_SPS, true);
    surface->SetProperty(AMF_VIDEO_ENCODER_INSERT_PPS, true);
  }
  AMF_RESULT r = e->encoder->SubmitInput(surface);
  if (r == AMF_INPUT_FULL) return WAITS;
  return r == AMF_NEED_MORE_INPUT ? AMF_OK : r;
}

// WAITS: no frame yet. The data is there until the next call.
extern "C" int xove_amf_take(Encoder* e, const uint8_t** data, size_t* size, int64_t* time_us, int* whole) {
  amf::AMFDataPtr out;
  AMF_RESULT r = e->encoder->QueryOutput(&out);
  if (r == AMF_REPEAT || (r == AMF_OK && !out)) return WAITS;
  if (r != AMF_OK) return r;
  e->held = amf::AMFBufferPtr(out);
  amf_int64 kind = -1;
  e->held->GetProperty(AMF_VIDEO_ENCODER_OUTPUT_DATA_TYPE, &kind);
  *data = static_cast<const uint8_t*>(e->held->GetNative());
  *size = e->held->GetSize();
  *time_us = e->held->GetPts() / 10;
  *whole = kind == AMF_VIDEO_ENCODER_OUTPUT_DATA_TYPE_IDR;
  return AMF_OK;
}

extern "C" void xove_amf_limit(Encoder* e, int64_t bits) { set_limit(e->encoder, bits); }

extern "C" void xove_amf_close(Encoder* e) {
  e->held = nullptr;
  e->encoder->Terminate();
  e->encoder = nullptr;
  e->context->Terminate();
  delete e;
}
