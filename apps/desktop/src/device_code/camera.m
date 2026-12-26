// The capture queue owns the session. Pass only the first decoded QR result
// back to Desktop. No frame, file or camera pointer crosses the Rust boundary.
#import <AVFoundation/AVFoundation.h>
#import <Vision/Vision.h>

@interface MooseCamera : NSObject <AVCaptureVideoDataOutputSampleBufferDelegate>
@property(nonatomic, strong) AVCaptureSession *session;
@property(nonatomic, strong) dispatch_queue_t queue;
@property(atomic) BOOL closed;
@property(atomic) BOOL failed;
@property(atomic, copy) NSData *result;
@end

@implementation MooseCamera

- (void)start {
    if (self.closed) return;
    AVCaptureDevice *camera = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    AVCaptureDeviceInput *input = camera ? [AVCaptureDeviceInput deviceInputWithDevice:camera error:NULL] : nil;
    AVCaptureSession *session = [AVCaptureSession new];
    if (!input || ![session canAddInput:input]) {
        self.failed = YES;
        return;
    }
    [session addInput:input];
    AVCaptureVideoDataOutput *output = [AVCaptureVideoDataOutput new];
    output.alwaysDiscardsLateVideoFrames = YES;
    if (![session canAddOutput:output]) {
        self.failed = YES;
        return;
    }
    [session addOutput:output];
    if ([session canSetSessionPreset:AVCaptureSessionPreset1280x720])
        session.sessionPreset = AVCaptureSessionPreset1280x720;
    [output setSampleBufferDelegate:self queue:self.queue];
    if (self.closed) return;
    self.session = session;
    [session startRunning];
    self.failed = !session.isRunning;
}

- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)sample
       fromConnection:(AVCaptureConnection *)connection {
    @autoreleasepool {
        if (self.closed || self.result || self.failed) return;
        CVPixelBufferRef pixels = CMSampleBufferGetImageBuffer(sample);
        if (!pixels) return;
        VNDetectBarcodesRequest *request = [VNDetectBarcodesRequest new];
        request.symbologies = @[ VNBarcodeSymbologyQR ];
        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc]
            initWithCVPixelBuffer:pixels options:@{}];
        if (![handler performRequests:@[ request ] error:NULL]) {
            self.failed = YES;
            return;
        }
        if (!request.results.count) return;
        VNBarcodeObservation *qr = request.results.firstObject;
        NSString *text = qr.payloadStringValue;
        // Ambiguous or non-text symbols must fail closed.
        self.result = (request.results.count == 1 && text.length == 64)
            ? ([text dataUsingEncoding:NSASCIIStringEncoding] ?: [NSData data]) : [NSData data];
    }
}
@end

void *moose_camera_open(void) {
    // An unbundled command-line build can lack a camera usage description.
    // Avoid invoking the privacy prompt in that case.
    if (![NSBundle.mainBundle objectForInfoDictionaryKey:@"NSCameraUsageDescription"]) return NULL;
    MooseCamera *camera = [MooseCamera new];
    camera.queue = dispatch_queue_create("com.mooseoft.device-qr", DISPATCH_QUEUE_SERIAL);
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
        if (granted) dispatch_async(camera.queue, ^{ [camera start]; });
        else camera.failed = YES;
    }];
    return (__bridge_retained void *)camera;
}

int moose_camera_poll(void *handle, uint8_t output[64]) {
    MooseCamera *camera = (__bridge MooseCamera *)handle;
    if (camera.failed) return -1;
    NSData *result = camera.result;
    if (!result) return 0;
    if (result.length != 64) return 2;
    [result getBytes:output length:64];
    return 1;
}

void moose_camera_close(void *handle) {
    MooseCamera *camera = (__bridge_transfer MooseCamera *)handle;
    camera.closed = YES;
    dispatch_async(camera.queue, ^{
        [camera.session stopRunning];
        camera.session = nil;
    });
}
