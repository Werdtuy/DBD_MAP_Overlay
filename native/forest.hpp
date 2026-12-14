#pragma once
#include <QtWidgets/QtWidgets>
#include <cmath>
#include <array>

// Coordinates stay in the artwork's 16:9 space, independently of the preview crop.
class Forest {
    static constexpr int W=960,H=540,Frames=192;
    QImage still,frame;
    QElapsedTimer clock;
    std::array<uchar,512*128> mist{};
    static float ramp(float v){v=qBound(0.f,v,1.f);return v*v*(3-2*v);}
    static float mix(float a,float b,float f){return a+(b-a)*f;}
    static float hash(int x,int y){
        quint32 n=quint32(x)*0x9e3779b9u+quint32(y)*0x85ebca6bu;
        n=(n^(n>>16))*0x7feb352du;
        n=(n^(n>>15))*0x846ca68bu;
        return float((n^(n>>16))&65535)/65535.f;
    }
    static float noise(float x,float y,int period){
        int i=int(x),j=int(y);
        float a=ramp(x-i),b=ramp(y-j);
        int k=(i+1)%period;
        return mix(mix(hash(i,j),hash(k,j),a),mix(hash(i,j+1),hash(k,j+1),a),b);
    }
    static QRgb blend(QRgb a,QRgb b,unsigned f){
        constexpr unsigned mask=0xff00ff;
        return 0xff000000|((((a&mask)*(256-f)+(b&mask)*f)>>8)&mask)|
            ((((a&0xff00)*(256-f)+(b&0xff00)*f)>>8)&0xff00);
    }
    // Draw individual leaf clusters along the silhouette, never resample the artwork.
    struct Twig{float x,y,angle,phase;QColor color;};
    QVector<Twig> twigs;
    void findTwigs(){
        for(int y=5;y<231;y+=4)for(int x=90;x<870;x+=4){
            float dx=qBlue(still.pixel(x+4,y))-qBlue(still.pixel(x-4,y));
            float dy=qBlue(still.pixel(x,y+4))-qBlue(still.pixel(x,y-4));
            if(dx*dx+dy*dy<450 || hash(x,y)>.42f)continue;
            QColor c=still.pixelColor(x,y);c.setAlpha(138);
            twigs.push_back({float(x),float(y),std::atan2(dy,dx),hash(y,x)*6.28f,c});
        }
    }
    void trees(float t){
        QPainter p(&frame);p.setPen(Qt::NoPen);
        p.setRenderHint(QPainter::Antialiasing);
        for(const auto &b:twigs){
            float gust=std::sin(1.8f*t-b.x*.014f+b.y*.008f)+.38f*std::sin(3.4f*t+b.phase);
            float a=b.angle+.38f*gust;
            p.setBrush(b.color);
            for(int j=0;j<7;j++){
                float d=2+j*1.25f,theta=a+.66f*std::sin(b.phase+j*3.6f);
                float x=b.x+d*(std::cos(theta)+gust*.27f);
                float y=b.y+d*std::sin(theta);
                p.drawEllipse(QPointF(x,y),2.5-j*.16,1.75-j*.1);
            }
        }
    }
    // Static forest haze behind the new fire. The existing logs remain fixed.
    void clearing(){
        for(int y=175;y<316;y++){
            auto row=reinterpret_cast<QRgb*>(still.scanLine(y));
            float w=48-15*ramp((y-249)/57.f);
            auto ambient=[&](int x){
                int r=0,g=0,b=0;
                for(int dy=-9;dy<=9;dy++)for(int dx=-4;dx<=4;dx++){
                    QRgb c=still.pixel(x+dx,y+dy);
                    r+=qRed(c);g+=qGreen(c);b+=qBlue(c);
                }
                return qRgb(r/171,g/171,b/171);
            };
            auto left=ambient(249),right=ambient(366);
            for(int x=255;x<360;x++){
                float coverage=ramp((w-std::abs(x-307))/12)*ramp((y-175)/32.f)*ramp((316-y)/10.f);
                float shade=4*(noise(x*.071f,y*.048f,512)-.5f)+5*(hash(x,y)-.5f);
                auto c=blend(left,right,(x-254)*256/107);
                QRgb haze=qRgb(qRed(c)+shade,qGreen(c)+shade,qBlue(c)+shade);
                row[x]=blend(row[x],haze,int(256*coverage));
            }
        }
    }
    // Each frame stores a new, transparent particle layer, not displaced background pixels.
    std::array<QImage,Frames> layers;
    static float cloud(float x,float y,int n){
        float f=std::fmod(y,float(n));if(f<0)f+=n;
        int j=int(f),k=(j+1)%n,i=int(x);
        float a=ramp(x-i),b=ramp(f-j);
        return mix(mix(hash(i,j),hash(i+1,j),a),mix(hash(i,k),hash(i+1,k),a),b);
    }
    QImage particles(int index){
        QImage sprite(112,184,QImage::Format_ARGB32_Premultiplied);
        sprite.fill(Qt::transparent);
        float phase=index/float(Frames),angle=6.2831853f*phase;
        for(int y=150;y<318;y++){
            auto row=reinterpret_cast<QRgb*>(sprite.scanLine(y-144));
            const float age=qBound(0.f,(298-y)/148.f,1.f);
            const float drift=age*(13+7*std::sin(angle*2-age*9))+3*std::sin(angle*3-age*13);
            const float width=20-15*age;
            float rise=y*.055f+phase*24;
            float curl=3.4f*std::sin(rise*1.5707963f)+1.4f*std::sin(rise*3.14159265f);
            for(int x=264;x<359;x++){
                float d=(x-309-drift-curl)/width;
                if(std::abs(d)>1.8f)continue;
                float density=.49f*cloud((x-curl)*.074f,rise,24)+.31f*cloud(x*.17f,rise*2,48)+.12f*cloud(x*.37f,rise*4,96)+.08f*(.5f+.5f*std::sin(rise*3.14159265f));
                float edge=ramp(1.22f-std::abs(d)+(density-.5f)*1.42f);
                float fade=(1-age)*(1-.55f*age)*ramp((306-y)/21.f);
                int alpha=int(240*fade*edge*ramp((density-.12f)*1.85f));
                int gray=int(10+age*18+density*8);
                row[x-252]=qPremultiply(qRgba(gray+3,gray,gray+1,alpha));
            }
        }
        QPainter p(&sprite);p.translate(-252,-144);
        p.setCompositionMode(QPainter::CompositionMode_SourceOver);
        // Turbulent fuel rises in several short, independently fed columns.
        for(int y=259;y<316;y++){
            float h=(316-y)/57.f;
            float sway=h*(5*std::sin(angle*5-h*6)+3*std::sin(angle*11-h*9));
            float rise=y*.14f+phase*144;
            for(int x=285;x<335;x++){
                float turbulence=cloud(x*.128f,rise,144)*.52f+cloud(x*.26f,rise*2,288)*.31f+cloud(x*.61f,rise*4,576)*.17f;
                float dx=x-309-sway;
                float fuel=0;
                for(int k=-2;k<=2;k++){
                    float dist=std::abs(dx-6*k-2*std::sin(phase*62.83185f+k*5-h*7));
                    fuel=qMax(fuel,1.f-dist/7.f-h*(.64f+.21f*std::abs(k)));
                }
                float hot=ramp((fuel*.6f+turbulence-.53f)*2.3f)*ramp((316-y)/7.f)*ramp((y-259)/8.f);
                hot*=ramp((22-std::abs(dx)-h*10)/7.f)*ramp((fuel+.07f)*3.6f);
                if(hot<.015f)continue;
                p.setPen(QColor(255,int(84+161*hot),int(18+183*hot*hot),int(252*std::sqrt(hot))));
                p.drawPoint(x,y);
            }
        }
        p.end();return sprite;
    }
    void fog(float t){
        // Two depth bands travel at different speeds through the clearing.
        for(int y=110;y<327;y++){
            auto out=reinterpret_cast<QRgb*>(frame.scanLine(y));
            float depth=ramp((y-110)/105.f)*ramp((327-y)/49.f);
            int u=int(18*t+11*std::sin(y*.038+t*.45));
            int v=int(8*t+6*std::sin(y*.043+t*.31));
            auto row=[](int i){return 127-std::abs(127-i%254);};
            auto m1=mist.data()+512*row(y+int(5*std::sin(t*.47)));
            auto m2=mist.data()+512*row(y/2+int(4*std::cos(t*.28)));
            for(int x=50;x<910;x++){
                float density=(m1[(x-u)&511]+m2[(x/2-v)&511]*.78f-143.f);
                float mask=ramp((430-std::abs(x-480))/185.f)*qBound(.12f,(qBlue(out[x])-12)*.031f,1.f);
                mask*=.20f+.80f*ramp(std::abs(x-310)/65.f);
                int amount=qBound(0,int(density*depth*mask*.39f),66);
                out[x]=blend(out[x],qRgb(158,152,158),amount);
            }
        }
    }
    void fire(float t){
        float pulse=.54f+.22f*std::sin(t*7.3f)+.15f*std::sin(t*12.7f)+.09f*std::cos(t*19);
        float gust=std::sin(t*2.1f)+.48f*std::sin(t*4.9f);
        int index=int(t*24)%Frames;
        if(layers[index].isNull())layers[index]=particles(index);
        QPainter p(&frame);p.setPen(Qt::NoPen);p.setRenderHint(QPainter::Antialiasing);
        p.drawImage(252,144,layers[index]);
        p.setCompositionMode(QPainter::CompositionMode_Plus);
        auto glow=[&](float x,float y,float w,float h,int alpha){
            p.save();p.translate(x,y);p.scale(w,h);
            QRadialGradient g(0,0,1);g.setColorAt(0,QColor(255,117,30,alpha));g.setColorAt(1,QColor(226,69,9,0));
            p.setBrush(g);p.drawEllipse(QPointF(0,0),1.,1.);p.restore();
        };
        glow(310,304,47,53,15+int(39*pulse));
        glow(310,340,117,17,6+int(27*pulse));
        for(int i=0;i<23;i++){
            float age=std::fmod(t*(.32f+hash(i,8)*.54f)+hash(i,5),1.f);
            float x=309+(hash(i,9)-.5f)*23+age*(10*gust+13*std::sin(i+t*2+age*3));
            float y=310-age*(44+hash(i,13)*50);
            float r=.3f+.55f*hash(i,1);
            p.setBrush(QColor(255,146,55,int(220*(1-age)*(1-age))));
            p.drawEllipse(QPointF(x,y),r,r*1.65);
        }
    }
public:
    Forest():still(QImage("assets/campfire.png").scaled(W,H,Qt::IgnoreAspectRatio,Qt::SmoothTransformation).convertToFormat(QImage::Format_RGB32)),frame(W,H,QImage::Format_RGB32){
        for(int y=0;y<128;y++)for(int x=0;x<512;x++){
            float a=0,weight=.54f;
            for(int n=4;n<=64;n*=2){
                a+=weight*noise(x*n/512.f,y*n/96.f,n);weight*=.52f;
            }
            mist[y*512+x]=uchar(qBound(0,int(255*a),255));
        }
        if(!still.isNull()){clearing();findTwigs();}
        clock.start();
    }
    void render(){
        if(still.isNull()){frame.fill(QColor("#221b19"));return;}
        float t=clock.elapsed()/1000.f;
        memcpy(frame.bits(),still.constBits(),still.sizeInBytes());
        trees(t);fog(t);fire(t);
    }
    void draw(QPainter &p,QSize size){
        QSize s=frame.size().scaled(size,Qt::KeepAspectRatioByExpanding);
        p.drawImage(QRect((size.width()-s.width())/2,(size.height()-s.height())/2,s.width(),s.height()),frame);
    }
};
