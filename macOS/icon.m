#import <Cocoa/Cocoa.h>
int main(int argc, char **argv) {
    @autoreleasepool {
        NSBitmapImageRep *im =
            [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                    pixelsWide:1024
                                                    pixelsHigh:1024
                                                 bitsPerSample:8
                                               samplesPerPixel:4
                                                      hasAlpha:YES
                                                      isPlanar:NO
                                                colorSpaceName:NSDeviceRGBColorSpace
                                                  bitmapFormat:NSBitmapFormatAlphaNonpremultiplied
                                                   bytesPerRow:4096
                                                  bitsPerPixel:32];
        if (fread(im.bitmapData, 4096, 1024, stdin) != 1024)
            return 1;
        return [[im representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:@(argv[1])
                                                                                      atomically:YES]
                   ? 0
                   : 1;
    }
}
