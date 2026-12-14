#pragma once
#include <QtWidgets/QtWidgets>
struct Root: QWidget{ QPixmap grain{"assets/oak.png"};
 void paintEvent(QPaintEvent*) override{QPainter p(this);p.fillRect(rect(),QColor("#080505"));p.setOpacity(.205);p.drawTiledPixmap(rect(),grain);}
};
static QColor amber("#f5ae66"),ink("#27170e"),muted("#baada5");
static QFont face(int px,int weight=500){
 QFont f("Segoe UI");f.setPixelSize(px);f.setWeight(QFont::Weight(weight));return f;
}
static QPixmap glyph(QString id,QColor col,int size=18){
 QPixmap pm(size*3,size*3);pm.setDevicePixelRatio(3);pm.fill(Qt::transparent);QPainter p(&pm);p.setRenderHint(QPainter::Antialiasing);
 p.scale(size/24.,size/24.);p.setPen(QPen(col,1.8,Qt::SolidLine,Qt::RoundCap,Qt::RoundJoin));
 auto line=[&](int a,int b,int c,int d){p.drawLine(a,b,c,d);};
 auto circ=[&](int x,int y,int r){p.drawEllipse(QPoint(x,y),r,r);};
 if(id=="brand"){p.setPen(Qt::NoPen);int x=1;for(auto c:{amber,QColor("#b66a38"),QColor("#ffdaa2")}){
 p.setBrush(c);int y=x==9?4:1;p.drawPolygon(QPolygon{{x,y+3},{x+6,7-y},{x+6,23-y},{x,y+19}});x+=8;}}
 else if(id=="general"){p.drawPolyline(QPolygon{{2,7},{12,2},{22,7},{12,12},{2,7}});for(int y:{12,17}){line(2,y,12,y+5);line(12,y+5,22,y);}}
 else if(id=="players"){circ(9,8,3);p.drawArc(2,14,14,11,0,2880);p.drawArc(12,5,7,7,-1100,2400);p.drawArc(11,14,11,11,0,1100);}
 else if(id=="overlay"||id=="scan"){for(int i=0;i<4;i++){line(3,8,3,3);line(3,3,8,3);p.translate(24,0);p.rotate(90);}line(4,12,20,12);}
 else if(id=="hotkeys"){p.drawRoundedRect(QRect(2,5,20,14),3,3);for(int x:{6,10,14,18})for(int y:{9,12})p.drawPoint(x,y);line(8,15,16,15);}
 else if(id=="appearance"){circ(12,12,3);for(int i=0;i<8;i++){p.translate(12,12);p.rotate(45);p.translate(-12,-12);p.drawPolyline(QPolygonF{{9,5},{10.5,4},{11,2},{13,2},{13.5,4},{15,5}});}}
 else if(id=="about"){p.drawRoundedRect(QRect(2,4,20,16),3,3);line(6,9,9,12);line(9,12,6,15);line(12,15,17,15);}
 else if(id=="updates"||id=="reset_view"){p.drawArc(4,4,16,16,160*16,-300*16);line(3,4,3,10);line(3,10,9,10);}
 else if(id=="library"){p.drawPolyline(QPolygon{{2,5},{9,2},{15,5},{22,2},{22,19},{15,22},{9,19},{2,22},{2,5}});line(9,2,9,19);line(15,5,15,22);}
 else if(id=="test_overlay"){p.drawRoundedRect(QRect(2,4,20,13),2,2);line(12,17,12,21);line(8,21,16,21);}
 else if(id=="more"){for(int i:{0,1,2}){int y=5+i*7,x=i==1?15:8;line(3,y,x-2,y);line(x+2,y,21,y);circ(x,y,2);}}
 else if(id=="cycle_variant"){p.drawRoundedRect(QRect(3,7,14,14),2,2);line(8,3,21,3);line(21,3,21,16);}
 else if(id=="eye"){p.drawEllipse(QRect(3,6,18,12));circ(12,12,3);}
 return pm;
}
struct Nav:QPushButton{
 QString key;
 Nav(QString t,QString id):QPushButton(t),key(id){setCheckable(true);setFixedSize(QFontMetrics(face(14,600)).horizontalAdvance(t)+54,68);setStyleSheet("background:transparent;border:0;padding:0");}
 void paintEvent(QPaintEvent*)override{
 QPainter p(this);p.setRenderHint(QPainter::Antialiasing);auto color=isChecked()?amber:underMouse()?QColor("#fff8ef"):muted;
 p.setFont(face(14,600));p.setPen(color);p.drawPixmap(14,25,glyph(key,color,18));p.drawText(rect().adjusted(40,0,0,0),Qt::AlignVCenter|Qt::AlignLeft,text());
 if(isChecked()){p.fillRect(10,height()-3,width()-20,3,amber);}
 }
};
struct Toggle:QCheckBox{
 Toggle(QString s):QCheckBox(s){setMinimumHeight(30);}
 QSize sizeHint()const override{return {fontMetrics().horizontalAdvance(text())+60,32};}
 bool hitButton(const QPoint&p)const override{return rect().contains(p);}
 void paintEvent(QPaintEvent*)override{
 QPainter p(this);p.setRenderHint(QPainter::Antialiasing);p.setPen(Qt::NoPen);
 int y=height()/2-11;QColor c=isChecked()?amber:QColor("#544940");p.setBrush(underMouse()?c.lighter(110):c);p.drawRoundedRect(0,y,40,22,11,11);
 p.setBrush(isChecked()?ink:QColor("#e5dbd0"));p.drawEllipse(isChecked()?21:3,y+3,16,16);
 p.setPen(QColor("#f1e7dd"));p.setFont(face(14,500));p.drawText(rect().adjusted(51,0,0,0),Qt::AlignVCenter|Qt::AlignLeft,text());
 }
};
#include "forest.hpp"
struct Stage:QLabel{
 Forest forest;
 QTimer timer;
 bool pending=true;
 Stage(){
  timer.setInterval(42);
  connect(&timer,&QTimer::timeout,this,[this]{
   if(window()->isMinimized()||!isVisible())return;
   pending=true;update();
  });
 }
 void showEvent(QShowEvent *e)override{QLabel::showEvent(e);pending=true;timer.start();}
 void hideEvent(QHideEvent *e)override{timer.stop();QLabel::hideEvent(e);}
 QSize minimumSizeHint()const override{return {240,300};}
 QSize sizeHint()const override{return {680,500};}
 void paintEvent(QPaintEvent*)override{
 QPainter p(this);p.setRenderHint(QPainter::Antialiasing);p.setRenderHint(QPainter::SmoothPixmapTransform);
 QPainterPath clip;clip.addRoundedRect(QRectF(rect()).adjusted(.5,.5,-.5,-.5),17,17);p.setClipPath(clip);
 auto w=width(),h=height();
 if(pending){forest.render();pending=false;}
 forest.draw(p,size());
 QLinearGradient g(0,0,0,h);g.setColorAt(0,QColor(17,13,12,135));g.setColorAt(.23,QColor(7,15,20,10));g.setColorAt(.64,QColor(4,11,19,5));g.setColorAt(1,QColor(15,10,8,244));p.fillRect(rect(),g);
 auto pm=pixmap();
 if(!pm.isNull() && pm.width()!=pm.height()){
  const auto box=pm.size().scaled(qMax(1,w-36),pm.height(),Qt::KeepAspectRatio);
  p.drawPixmap(QRect((w-box.width())/2,(h-box.height())/2,box.width(),box.height()),pm);
 }else if(!pm.isNull()){
 auto extent=qMin(qMin(w-80,h-165),qRound(pm.width()*1.18));int x=(w-extent)/2+w/18,y=(h-extent)/2-15;
 QRadialGradient glow(w/2+w/18,h/2-15,extent*.78);glow.setColorAt(0,QColor(12,8,7,165));glow.setColorAt(1,QColor(12,8,7,0));p.fillRect(rect(),glow);
 p.drawPixmap(x,y,extent,extent,pm);
 p.save();p.translate(w/2.+w/18,h/2.-15);p.setPen(QPen(QColor(255,217,169,165),1.5,Qt::SolidLine,Qt::RoundCap));
 for(int i=0;i<4;i++){int d=extent/2+13;p.drawLine(-d,-d,-d+15,-d);p.drawLine(-d,-d,-d,-d+15);p.rotate(90);}p.restore();}
 p.setPen(QPen(QColor(240,202,167,55),1));p.drawPath(clip);
 }
};
struct Picker:QWidget{
 QString selected;std::function<void(QString)>changed;
 QList<QPair<QString,QPointF>> points()const{
 QList<QPair<QString,QPointF>> list;for(int r=0;r<4;r++)for(int c=0;c<4;c++)if(!r||!c||r==3||c==3)
 list.append({QString("grid_%1_%2").arg(r).arg(c),QPointF(28+(width()-56)*c/3.,20+(height()-40)*r/3.)});return list;}
 void mousePressEvent(QMouseEvent*e)override{double best=1e10;for(auto [s,p]:points()){double d=QLineF(p,e->position()).length();if(d<best){best=d;selected=s;}}update();changed(selected);}
 void paintEvent(QPaintEvent*)override{
 QPainter p(this);p.setRenderHint(QPainter::Antialiasing);p.setBrush(QColor("#191617"));p.setPen(QColor("#483e38"));p.drawRoundedRect(rect().adjusted(1,1,-1,-1),10,10);
 p.setPen(QColor("#372e2b"));for(int x=width()/2%13;x<width()-6;x+=13)for(int y=height()/2%13;y<height()-6;y+=13)if(x>6&&y>6)p.drawPoint(x,y);
 p.setPen(QPen(QColor("#6b584b"),1));p.drawLine(width()/2-6,height()/2,width()/2+6,height()/2);p.drawLine(width()/2,height()/2-6,width()/2,height()/2+6);
 for(auto [s,pt]:points()){bool on=selected==s;bool hover=underMouse()&&QLineF(pt,mapFromGlobal(QCursor::pos())).length()<22;QRectF r(0,0,31,20);r.moveCenter(pt);p.setBrush(on?amber:hover?QColor("#69503e"):QColor("#362f2c"));p.setPen(on?amber:QColor("#594a40"));p.drawRoundedRect(r,4,4);if(on){p.setPen(QPen(ink,1.8,Qt::SolidLine,Qt::RoundCap,Qt::RoundJoin));p.drawPolyline(QPolygonF{pt+QPointF(-5,0),pt+QPointF(-1,4),pt+QPointF(6,-4)});}}
 }
 void mouseMoveEvent(QMouseEvent*)override{update();}
 void leaveEvent(QEvent*)override{update();}
};
