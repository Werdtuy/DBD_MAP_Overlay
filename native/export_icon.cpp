// Export the header's vector glyph to the Windows resource and Qt window icon.
#include "paint.hpp"
int main(int argc,char **argv) {
    QApplication app(argc,argv);
    const QList<int> sizes={16,20,24,32,40,48,64,128,256};
    QFile file("assets/app_icon.ico");
    if(!file.open(QIODevice::WriteOnly))return 1;
    QDataStream ico(&file);
    ico.setByteOrder(QDataStream::LittleEndian);
    ico<<quint16(0)<<quint16(1)<<quint16(sizes.size());
    quint32 offset=6+16*sizes.size();
    QByteArray pixels;
    for(int size:sizes){
        QImage image=glyph("brand",amber,size).toImage().scaled(size,size,Qt::KeepAspectRatio,Qt::SmoothTransformation);
        image.setDevicePixelRatio(1);
        QByteArray bytes;
        QBuffer out(&bytes);
        if(!out.open(QIODevice::WriteOnly)||!image.save(&out,"PNG"))return 2;
        if(size==256&&!image.save("assets/app_icon.png"))return 3;
        ico<<quint8(size)<<quint8(size)<<quint16(0)<<quint16(1)<<quint16(32)<<quint32(bytes.size())<<offset;
        pixels+=bytes;
        offset+=bytes.size();
    }
    return file.write(pixels)==pixels.size()?0:4;
}
