#include "paint.hpp"
#include "campfire.hpp"
static QHash<QString,QWidget*> widgets;
static QQueue<QString> queue;
static QEventLoop* loop; static void send(QString id,QString value={}){queue.enqueue(id+"="+value);if(loop)loop->quit();}
static QByteArray reply;
static const char* ret(QString v){reply=v.toUtf8();return reply.constData();}
static int argc=1;
static char appname[]="DBDCompanionOverlay";
static char* argv[]={appname,nullptr};
static QApplication* app;
static QWidget* root;
// Only enabled tasks own a scheduled callback. Cancel queued ticks as well.
static QHash<QString,QTimer*> jobs;
static void schedule(const QString &id,int ms){
 auto timer=jobs.value(id);
 queue.removeAll(id+"=");
 if(ms<=0){
  if(timer){timer->stop();jobs.remove(id);timer->deleteLater();}
  return;
 }
 if(!timer){
  timer=new QTimer(app);jobs.insert(id,timer);
  QObject::connect(timer,&QTimer::timeout,[id]{
   if(!queue.contains(id+"="))send(id);
  });
 }
 timer->start(ms);
}
static bool editing(QWidget *w){
 return qobject_cast<QLineEdit*>(w)||qobject_cast<QAbstractSpinBox*>(w)||
        (w&&qobject_cast<QAbstractSpinBox*>(w->parentWidget()));
}
// Intercept the configured shortcut before QListWidget runs type-to-search.
struct VariantShortcut : QObject {
 int key=0,mods=0;
 bool eventFilter(QObject *receiver,QEvent *ev) override{
  if(!key||ev->type()!=QEvent::KeyPress)return false;
  auto w=qobject_cast<QWidget*>(receiver);
  if(!w||w->window()!=root||editing(w)||editing(app->focusWidget()))return false;
  auto e=static_cast<QKeyEvent*>(ev);
  auto m=e->modifiers();
  int flags=(m.testFlag(Qt::ControlModifier)?1:0)|(m.testFlag(Qt::ShiftModifier)?2:0)|
            (m.testFlag(Qt::AltModifier)?4:0)|(m.testFlag(Qt::MetaModifier)?8:0);
  if(int(e->nativeVirtualKey())!=key||mods!=flags)return false;
  if(!e->isAutoRepeat())send("cycle_variant");
  return true;
 }
};
static VariantShortcut shortcut;

static void add(QString id,QString spec,QString text){
 auto a=spec.split(' ');auto parent=widgets.value(a[0]);auto kind=a[1];
 QWidget*w=nullptr;
 if(kind=="root"){root=w=new Root;w->setWindowIcon(app->windowIcon());w->setWindowTitle("DBD Companion Overlay");w->resize(1380,820);w->setMinimumSize(1090,700);w->setStyleSheet(text);}
 else if(kind=="overlay"){w=new QWidget(nullptr,Qt::Tool|Qt::FramelessWindowHint|Qt::WindowStaysOnTopHint|Qt::WindowTransparentForInput|Qt::WindowDoesNotAcceptFocus);w->setAttribute(Qt::WA_TranslucentBackground);w->setAttribute(Qt::WA_ShowWithoutActivating);}
 else if(kind=="scroll"){auto s=new QScrollArea;s->setWidgetResizable(true);w=s;}
 else if(kind=="stack")w=new QStackedWidget;
 else if(kind=="v"||kind=="h") w=new QFrame;
 else if(kind=="stretch"){static_cast<QBoxLayout*>(parent->layout())->addStretch(1);return;}
 else if(kind=="label"||kind=="logo"||kind=="stage"){
 auto l=kind=="stage"?static_cast<QLabel*>(new Stage):new QLabel(text);w=l;l->setTextFormat(Qt::PlainText);
 if(kind=="logo"){l->setFixedSize(33,33);l->setPixmap(glyph("brand",amber,32));}
 if(kind=="stage"||a.contains("center"))l->setAlignment(Qt::AlignCenter);
 if(a.contains("right"))l->setAlignment(Qt::AlignVCenter|Qt::AlignRight);if(a.contains("wrap"))l->setWordWrap(true);
 if(a.contains("title"))l->setFont(QFont("Segoe UI",16,QFont::Bold));
 }else if(kind=="button"||kind=="nav"||kind=="toggle"){
 QAbstractButton*b;
 if(kind=="nav")b=new Nav(text,id);
 else if(kind=="toggle")b=new Toggle(text);else b=new QPushButton(text);
 if(a.contains("icon")){b->setIcon(glyph(id,a.contains("secondary")?QColor("#e8dacb"):ink));b->setIconSize({18,18});}
 b->setProperty("secondary",a.contains("secondary"));b->setCursor(Qt::PointingHandCursor);w=b;
 QObject::connect(b,&QAbstractButton::clicked,[id](bool v){send(id,QString::number(v));});
 }else if(kind=="picker"){
 auto p=new Picker;w=p;p->setMouseTracking(true);p->setMinimumSize(235,155);p->setCursor(Qt::PointingHandCursor);p->changed=[id](QString s){send(id,s);};
 }else if(kind=="slider"||kind=="spin"){
 if(kind=="slider"){auto s=new QSlider(Qt::Horizontal);w=s;s->setRange(a[2].toInt(),a[3].toInt());QObject::connect(s,&QSlider::valueChanged,[id](int i){send(id,QString::number(i));});}
 else{auto s=new QSpinBox;w=s;s->setRange(0,999);QObject::connect(s,&QSpinBox::valueChanged,[id](int i){send(id,QString::number(i));});}
 }else if(kind=="entry"){auto e=new QLineEdit;w=e;e->setPlaceholderText(text);e->setReadOnly(a.contains("readonly"));if(id=="filter")QObject::connect(e,&QLineEdit::textEdited,[id,e]{send(id,e->text());});else QObject::connect(e,&QLineEdit::editingFinished,[id,e]{send(id,e->text());});}
 else if(kind=="list"){auto l=new QListWidget;w=l;QObject::connect(l,&QListWidget::currentTextChanged,[id](const QString &name){if(!name.isEmpty())send(id,name);});}
 else if(kind=="combo"){auto c=new QComboBox;w=c;QObject::connect(c,&QComboBox::activated,[id](int i){send(id,QString::number(i));});}
 else if(kind=="log"){auto l=new QPlainTextEdit;w=l;l->setPlainText(text);l->setReadOnly(true);l->setMaximumBlockCount(1500);}
 else qFatal("unknown widget");
 if(kind=="v"||kind=="h"||kind=="root"||kind=="overlay"||kind=="stage"){
 QBoxLayout*l=kind=="h"?static_cast<QBoxLayout*>(new QHBoxLayout(w)):new QVBoxLayout(w);l->setContentsMargins(0,0,0,0);l->setSpacing(6);}
 int stretch=0;
 for(auto opt:a.mid(2)){
 auto kv=opt.split(':');if(kv.size()!=2)continue;
 auto k=kv[0],v=kv[1];int i=v.toInt();
 if(k=="role")w->setObjectName(v);if(k=="stretch")stretch=i;
 if(k=="width")w->setFixedWidth(i);if(k=="height")w->setFixedHeight(i);
 if(k=="minw")w->setMinimumWidth(i);if(k=="minh")w->setMinimumHeight(i);if(k=="maxw")w->setMaximumWidth(i);if(k=="maxh")w->setMaximumHeight(i);
 if(k=="gap")w->layout()->setSpacing(i);
 if(k=="pad"){auto z=v.split(',');if(z.size()==4)w->layout()->setContentsMargins(z[0].toInt(),z[1].toInt(),z[2].toInt(),z[3].toInt());else w->layout()->setContentsMargins(i,i,i,i);}
 }
 if(w->objectName()=="build"||w->objectName()=="key")w->setFixedHeight(26);if(!id.isEmpty())widgets[id]=w;
 if(!parent)return;
 if(auto s=qobject_cast<QStackedWidget*>(parent))s->addWidget(w);
 else if(auto scroll=qobject_cast<QScrollArea*>(parent))scroll->setWidget(w);
 else static_cast<QBoxLayout*>(parent->layout())->addWidget(w,stretch);
}
extern "C" __declspec(dllexport) void pixels(const char* id,const uchar* rgba,int width,int height){
 auto l=qobject_cast<QLabel*>(widgets.value(QString::fromUtf8(id)));if(QString::fromUtf8(id)=="picture")l->setFixedSize(width,height);if(l)if(auto fire=l->findChild<QWidget*>("waitingFire"))fire->hide();if(l)l->setPixmap(QPixmap::fromImage(QImage(rgba,width,height,QImage::Format_RGBA8888).copy()));
}
extern "C" __declspec(dllexport) const char* qt(const char* op,const char* key,const char* arg){
 QString cmd=QString::fromUtf8(op),id=QString::fromUtf8(key),v=QString::fromUtf8(arg);
 if(cmd=="init"){app=new QApplication(argc,argv);app->installEventFilter(&shortcut);app->setQuitOnLastWindowClosed(false);QPixmap logo;
 if(!logo.loadFromData(QByteArray::fromBase64(v.toLatin1()),"PNG"))return "missing icon";
 QIcon icon;for(int size:{16,20,24,32,40,48,64,128,256})icon.addPixmap(logo.scaled(size,size,Qt::KeepAspectRatio,Qt::SmoothTransformation));
 app->setWindowIcon(icon);return "";}
 if(cmd=="end"){auto top=app->topLevelWidgets();widgets.clear();for(auto w:top)if(w==root||w->windowType()==Qt::Tool)w->hide();delete root;delete app;return "";}
 if(cmd.startsWith("add ")){add(id,cmd.mid(4),v);return "";}
 if(cmd=="schedule"){schedule(id,v.toInt());return "";}
 if(cmd=="scheduled")return jobs.contains(id)?"1":"0";
 if(cmd=="reschedule"){if(jobs.contains(id))schedule(id,v.toInt());return "";}
 if(cmd=="next"){
 if(queue.isEmpty()){QEventLoop ev;loop=&ev;QTimer::singleShot(v.toInt(),&ev,&QEventLoop::quit);ev.exec();loop=nullptr;}
 if(!root->isVisible())return "quit=";
 return queue.isEmpty()?"":ret(queue.dequeue());}
 if(cmd=="bind_variant"){shortcut.key=id.toInt();shortcut.mods=v.toInt();return "";}
 if(cmd=="active")return root->isActiveWindow()?"1":"0";
 if(cmd=="test_variant_key"){
  auto list=static_cast<QListWidget*>(widgets.value("maps"));
  QKeyEvent press(QEvent::KeyPress,Qt::Key_C,Qt::NoModifier,0,67,0,"c");
  QApplication::sendEvent(list,&press);
  return ret(list->currentItem()->text());
 }
 if(cmd=="selected_map")return ret(static_cast<QListWidget*>(widgets.value("maps"))->currentItem()->text());
 if(cmd=="editing")return qobject_cast<QLineEdit*>(app->focusWidget())||qobject_cast<QSpinBox*>(app->focusWidget())?"1":"0";
 if(cmd=="pump"){app->processEvents();return "";}
 if(cmd=="screens"){QStringList names;for(auto s:app->screens()){auto r=s->geometry();names<<QString("%1|%2|%3|%4|%5|%6").arg(s->name()).arg(r.x()).arg(r.y()).arg(r.width()).arg(r.height()).arg(s->devicePixelRatio());}return ret(names.join('\n'));}
 if(cmd=="clip"){app->clipboard()->setText(v);return "";}
 if(cmd=="input")return ret(QInputDialog::getText(root,id,v));
 if(cmd=="files")return ret(QFileDialog::getOpenFileNames(root,id,{},v).join('\n'));
 if(cmd=="file")return ret(QFileDialog::getOpenFileName(root,id,{},v));
 if(cmd=="info"){QMessageBox::information(root,id,v);return "";}
 if(cmd=="confirm")return ret(QMessageBox::question(root,id,v)==QMessageBox::Yes?"1":"0");
 if(cmd=="open"){QDesktopServices::openUrl(v.startsWith("https://")?QUrl(v):QUrl::fromLocalFile(v));return "";}
 auto w=widgets.value(id);if(!w)qFatal("Missing Qt control %s",key);
 QSignalBlocker block(w);int i=v.toInt();
 if(cmd=="click"){auto b=qobject_cast<QAbstractButton*>(w);if(b){block.unblock();b->click();}} if(cmd=="hidden_test")w->setAttribute(Qt::WA_DontShowOnScreen); if(cmd=="show")w->setVisible(i);
 if(cmd=="front"){w->showNormal();w->raise();w->activateWindow();}
 if(cmd=="min")w->showMinimized();
 if(cmd=="enabled")w->setEnabled(i);
 if(cmd=="bottom"){auto scroll=static_cast<QScrollArea*>(w);QTimer::singleShot(0,w,[scroll]{auto bar=scroll->verticalScrollBar();bar->setValue(bar->maximum());});}
 if(cmd=="viewable")return w->isVisible()&&!root->isMinimized()?"1":"0";
 if(cmd=="style")w->setStyleSheet(v);
 if(cmd=="opacity")w->setWindowOpacity(v.toDouble());
 if(cmd=="rect"){auto a=v.split(',');QRect rect(a[0].toInt(),a[1].toInt(),a[2].toInt(),a[3].toInt());auto s=app->screenAt(rect.center());if(s&&w->screen()!=s)w->setScreen(s);w->setFixedSize(rect.size());w->setGeometry(rect);}
 if(cmd=="grab")return ret(w->grab().save(v)?"1":"0");
 if(cmd=="append")static_cast<QPlainTextEdit*>(w)->appendPlainText(v);
 if(cmd=="get")return ret(static_cast<QLineEdit*>(w)->text());
 if(cmd=="items"){
 auto items=v.split('\n',Qt::SkipEmptyParts);
 if(auto l=qobject_cast<QListWidget*>(w)){l->clear();l->addItems(items);}
 if(auto c=qobject_cast<QComboBox*>(w)){c->clear();c->addItems(items);}
 }
 if(cmd=="forest_rate"){static_cast<Stage*>(w)->timer.setInterval(i?67:42);return "";}
 if(cmd=="waiting"){
  const auto dims=v.split(',');
  const int width=dims[0].toInt(),height=dims[1].toInt();
  QPixmap pm(width,height);pm.fill(Qt::transparent);
  QPainter p(&pm);p.setRenderHint(QPainter::Antialiasing);
  p.setPen(QPen(QColor(245,174,102,105),1));p.setBrush(QColor(19,16,15,237));
  p.drawRoundedRect(QRectF(.5,.5,width-1,height-1),9,9);
  const int side=qMin(height-2,width/4);
  const int left=side+7;
  const QRect area(left,0,width-left-9,height);
  const QString message=width<190?"waiting for\nmap update":"waiting for map update";
  int px=qBound(11,width/16,19);
  while(px>8 && QFontMetrics(face(px,600)).size(Qt::TextShowMnemonic,message).width()>area.width())--px;
  p.setFont(face(px,600));p.setPen(QColor("#f7ebdf"));p.drawText(area,Qt::AlignCenter,message);p.end();
  auto label=static_cast<QLabel*>(w);
  if(id=="picture")label->setFixedSize(width,height);
  label->setPixmap(pm);
  auto fire=static_cast<Campfire*>(label->findChild<QWidget*>("waitingFire"));
  if(!fire)fire=new Campfire(label);
  fire->start(width,side);
 }
 if(cmd=="fire_visible"){auto f=w->findChild<QWidget*>("waitingFire");return f&&!f->isHidden()?"1":"0";}
 if(cmd=="tip")w->setToolTip(v);
 if(cmd=="filter"){auto l=static_cast<QListWidget*>(w);for(int j=0;j<l->count();j++)l->item(j)->setHidden(!l->item(j)->text().contains(v,Qt::CaseInsensitive));}
 if(cmd=="set"){
 if(auto l=qobject_cast<QLabel*>(w))l->setText(v);
 else if(auto e=qobject_cast<QLineEdit*>(w))e->setText(v);
 else if(auto b=qobject_cast<QAbstractButton*>(w)){if(b->isCheckable())b->setChecked(i);else b->setText(v);}
 else if(auto p=qobject_cast<QStackedWidget*>(w))p->setCurrentIndex(i);
 else if(auto s=qobject_cast<QSlider*>(w))s->setValue(i);
 else if(auto s=qobject_cast<QSpinBox*>(w))s->setValue(i);
 else if(auto c=qobject_cast<QComboBox*>(w))c->setCurrentIndex(i);
 else if(auto l=qobject_cast<QListWidget*>(w))l->setCurrentRow(i);
 else if(auto l=qobject_cast<QPlainTextEdit*>(w))l->setPlainText(v);
 else if(auto p=dynamic_cast<Picker*>(w)){p->selected=v;p->update();}
 }
 return "";
}
