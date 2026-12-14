#pragma once
#include <QtWidgets/QtWidgets>
#include <cmath>

// A small transparent child limits repaints to the fire, including on high-DPI displays.
class Campfire final : public QWidget {
    QTimer tick;
    QElapsedTimer elapsed;
    int cardWidth;
    // Cache detailed surfaces on either side of the moving flame.
    QPixmap back,front;
    static QPixmap layer(bool near){
        QPixmap pm(168,168);pm.fill(Qt::transparent);
        QPainter p(&pm);p.scale(3,3);p.setRenderHint(QPainter::Antialiasing);
        p.setPen(Qt::NoPen);
        if(!near){
            p.setBrush(QColor(7,5,5,200));p.drawEllipse(QPointF(28,44),26,8);
            QRadialGradient coals(28,41,20);
            coals.setColorAt(0,QColor("#fffbc2"));coals.setColorAt(.38,QColor("#ff9e1b"));
            coals.setColorAt(.7,QColor("#cf3707"));coals.setColorAt(1,QColor("#361710"));
            p.setBrush(coals);p.drawEllipse(QPointF(28,41),21,6);
        }
        auto log=[&](double x,double y,double peak,double top,double w){
            p.save();p.translate(x,y);
            double len=std::hypot(peak-x,y-top);
            p.rotate(std::atan2(peak-x,y-top)*180/3.14159265);
            double r=w/2,lit=peak>x?-1:1;
            QLinearGradient bark(-lit*r,0,lit*r,0);
            bark.setColorAt(0,QColor("#211617"));bark.setColorAt(.25,QColor("#513023"));
            bark.setColorAt(.48,QColor("#4a2c23"));bark.setColorAt(.66,QColor("#75412c"));
            bark.setColorAt(.9,QColor("#b4572a"));bark.setColorAt(1,QColor("#ffcd6e"));
            p.setBrush(bark);p.setPen(Qt::NoPen);
            p.drawPolygon(QPolygonF{{-r,0},{-r*.87,-len+.8},{.1,-len-.5},{r*.78,-len},{r,.25}});
            for(int j=0;j<23;j++){
                double u=r*.72*sin(x*3+j*2.4),v=-1-fmod(2.7*j+x,len-6);
                p.setPen(QPen(j%3?QColor(32,12,5,175):QColor(249,158,83,125),.55));
                p.drawPolyline(QPolygonF{{u,v},{u+.38,v-2},{u-.12,v-4-j%3}});
            }
            // Foreshortened charred ends, edged by firelight.
            p.rotate(-std::atan2(peak-x,y-top)*39);
            p.setPen(QPen(QColor("#9d4922"),.48));p.setBrush(QColor("#1c1112"));
            p.drawEllipse(QPointF(0,0),r,r*.85);
            p.setPen(QPen(QColor("#41201b"),.42));p.setBrush(Qt::NoBrush);
            p.drawEllipse(QPointF(-.2,0),r*.62,r*.48);
            p.drawLine(QPointF(r*.12,.12),QPointF(r*.76,-r*.55));
            p.restore();
        };
        if(near){
            log(42,38,30,17,4.3);
            log(12,39,24,21,3.8);
            // A charred split branch crosses the central draft.
            for(auto edge:{false,true}){
                p.setPen(QPen(edge?QColor("#20191b"):QColor("#a04417"),edge?2.55:3.15,Qt::SolidLine,Qt::RoundCap));
                p.drawPolyline(QPolygonF{{36,37},{30,24},{24,13}});
                p.drawLine(QPointF(16,37),QPointF(26,18));
            }
            p.setPen(QPen(QColor("#693522"),.55));
            p.drawLine(QPointF(24,13),QPointF(29,23));
            p.drawLine(QPointF(29,23),QPointF(32,22));
            log(21,37,32,14,3.45);
            log(47,41,34,32,3.2);
            log(27,43,40,29,7.2);
            log(15,42,36,30,7.6);
            log(37,44,31,29,5.1);
            log(43,39,35,34,1.9);
        }
        for(int i=0;i<19;i++){
            double a=(i+.2)*6.2831853/19;
            if((sin(a)>0)!=near)continue;
            double x=28+22*cos(a),y=42+7.3*sin(a)+.6*cos(i*7);
            double r=3.5+.65*sin(i*13.7),h=1.95+.65*cos(i*2.6);
            p.save();p.translate(x,y);p.rotate(sin(i*6.9)*17);
            QRadialGradient rock(-cos(a)*r*.65,-h*.96,r*1.77);
            rock.setColorAt(0,QColor(near?"#ffba67":"#ff9a35"));
            rock.setColorAt(.24,QColor(near?"#aa7353":"#bd5727"));
            rock.setColorAt(.49,QColor("#62514a"));rock.setColorAt(.76,QColor("#393337"));
            rock.setColorAt(1,QColor("#171519"));
            p.setBrush(rock);p.setPen(QPen(QColor(24,15,14,185),.55));
            QPainterPath stone;stone.moveTo(-r,.32*h);
            stone.cubicTo(-r,-h,-.2*r,-1.35*h,.53*r,-.86*h);
            stone.quadTo(1.28*r,-.2*h,.89*r,.66*h);
            stone.cubicTo(.26*r,1.13*h,-.94*r,1.04*h,-r,.32*h);
            p.drawPath(stone);p.restore();
        }
        if(!near){log(8,40,23,31,4.5);log(42,38,27,32,5.1);}
        p.end();return pm;
    }
    void place(){
        auto host=parentWidget();
        move((host->width()-cardWidth)/2+4,(host->height()-height())/2);
    }
    bool eventFilter(QObject *obj,QEvent *e) override {
        if(e->type()==QEvent::Resize)place();
        return QWidget::eventFilter(obj,e);
    }
    void showEvent(QShowEvent*) override { place();tick.start(33); }
    void hideEvent(QHideEvent*) override { tick.stop(); }
    void paintEvent(QPaintEvent*) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.scale(width()/56.,height()/56.);
        const double t=elapsed.elapsed()/1000.;
        const double breeze=2.6*sin(3.1*t)+1.1*sin(8.2*t);
        const double heat=.5+.27*sin(8*t)+.23*sin(13.7*t);
        p.setPen(Qt::NoPen);
        QRadialGradient light(28,32,23+3*heat);
        light.setColorAt(0,QColor(255,139,34,180));
        light.setColorAt(.58,QColor(255,93,6,int(45+32*heat)));
        light.setColorAt(1,QColor(248,85,5,0));
        p.setBrush(light);p.drawEllipse(QRectF(1,5,54,51));
        p.setRenderHint(QPainter::SmoothPixmapTransform);
        p.drawPixmap(0,0,56,56,back);
        // Soft, overlapping wisps narrow and fade as they drift off the flame.
        for(int i=0;i<13;++i){
            const double age=fmod(t*.56+i/13.,1.);
            const double drift=age*(6+4*sin(t*2.1-age*5));
            const QPointF center(28+drift+2*sin(t*4-age*8),20-21*age);
            const double radius=4.6-3.3*age;
            const int alpha=int(65*(1-age)*(1-age)*qMin(1.,age*8));
            QRadialGradient puff(center,radius);
            puff.setColorAt(0,QColor(211,198,187,alpha));
            puff.setColorAt(.5,QColor(183,179,173,alpha/2));
            puff.setColorAt(1,QColor(150,147,144,0));
            p.setBrush(puff);
            p.drawEllipse(center,radius,radius);
        }
        // Independent rising sparks drift and cool as they leave the flame.
        for(int i=0;i<9;i++){
            double age=fmod(t*(.56+.075*(i%5))+.618*i,1.);
            double x=28+12*sin(i*4.13)+age*(breeze+3*sin(t*5+i));
            p.setBrush(QColor(255,201-i*12,75,int(245*(1-age))));
            p.drawEllipse(QPointF(x,36-33*age),.8,1.4-age*.5);
        }
        // A traveling bend propagates up each ribbon. Offset pulses break up the tips.
        auto flame=[&](double x,double y,double width,double height,double seed){
            const double pulse=t*(6.2+1.4*sin(seed))+seed;
            double surge=.5+.5*sin(t*2.8+seed*.4+sin(t*1.13+seed));
            double len=height*(.55+.42*surge+.12*sin(pulse)+.08*sin(pulse*2.23));
            const double lean=breeze*.82+2.4*sin(seed+3*t);
            QPolygonF ribbon;
            for(int j=0;j<=12;++j){
                double u=j/12.;
                double wave=sin(pulse-8*u)+.4*sin(1.72*pulse-13*u);
                double center=x+lean*u*u+(1.3*u+.32)*wave;
                double radius=width*(1-u)*(.85+.24*sin(pulse-11*u));
                ribbon.append({center-radius,y-u*len});
                ribbon.prepend({center+radius,y-u*len});
            }
            QLinearGradient g(0,y,0,y-len);
            g.setColorAt(0,QColor(255,92,6,105));g.setColorAt(.22,QColor(255,215,99,240));
            g.setColorAt(.44,QColor(255,239,153,240));g.setColorAt(.69,QColor(255,148,39,211));
            g.setColorAt(.9,QColor(255,98,16,171));g.setColorAt(1,QColor(255,163,46,25));
            p.setBrush(g);p.drawPolygon(ribbon);
        };
        flame(12,41,1.8,12,1);
        flame(16,39,2.3,17,5);
        flame(20,38,2.9,22,3);
        flame(23,37,2.4,17,1.3);
        flame(26,35,2.6,23,4.7);
        flame(29,35,2.3,22,2.4);
        flame(32,34,1.95,30,.25);
        flame(35,36,1.7,18,5.5);
        flame(39,38,2.1,18,1.8);
        flame(43,41,1.65,13,4.2);
        p.drawPixmap(0,0,56,56,front);
        p.setOpacity(.87);
        flame(25,32,1.65,17,2.7);
        flame(32,31,1.45,14,5.1);
        p.save();p.translate(19,42);p.rotate(29);p.translate(-19,-42);
        flame(19,42,1.2,12,2.3);
        p.restore();
        flame(11,42,1.4,10,2.1);
        flame(21,43,1.65,9,4.6);
        flame(32,44,1.35,11,3.8);
        flame(41,43,1.45,13,1.7);
    }
public:
    explicit Campfire(QWidget *host):QWidget(host),back(layer(false)),front(layer(true)){
        setObjectName("waitingFire");
        setAttribute(Qt::WA_TransparentForMouseEvents);
        host->installEventFilter(this);
        tick.setTimerType(Qt::PreciseTimer);
        connect(&tick,&QTimer::timeout,this,[this]{update();});
        elapsed.start();
    }
    void start(int width,int size){
        cardWidth=width;
        setFixedSize(size,size);
        place();raise();show();
    }
};
