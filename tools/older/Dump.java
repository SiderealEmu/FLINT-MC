import java.lang.reflect.*;import java.util.*;import java.util.jar.*;import java.io.*;import java.nio.file.*;
public class Dump{
 public static void main(String[] a)throws Exception{
  String jar=a[0];PrintStream out=new PrintStream(new FileOutputStream(a[1]));
  Class.forName("net.minecraft.SharedConstants").getMethod("tryDetectVersion").invoke(null);
  Class.forName("net.minecraft.server.Bootstrap").getMethod("bootStrap").invoke(null);
  Class<?> acc=Class.forName("net.minecraft.network.syncher.EntityDataAccessor");
  Class<?> sers=Class.forName("net.minecraft.network.syncher.EntityDataSerializers");
  Class<?> ser=Class.forName("net.minecraft.network.syncher.EntityDataSerializer");
  Method sid=sers.getMethod("getSerializedId",ser);
  Map<Object,String> names=new IdentityHashMap<>();
  TreeMap<Integer,String> byId=new TreeMap<>();
  for(Field f:sers.getDeclaredFields())if(Modifier.isStatic(f.getModifiers())&&ser.isAssignableFrom(f.getType())){f.setAccessible(true);Object s=f.get(null);names.put(s,f.getName());byId.put((Integer)sid.invoke(null,s),f.getName());}
  for(var e:byId.entrySet())out.println("S "+e.getKey()+" "+e.getValue());
  Map<Class<?>,List<String>> own=new HashMap<>();
  Method gid,gser;try{gid=acc.getMethod("id");gser=acc.getMethod("serializer");}catch(NoSuchMethodException e){gid=acc.getMethod("getId");gser=acc.getMethod("getSerializer");}
  try(JarFile j=new JarFile(jar)){for(var en:Collections.list(j.entries())){String n=en.getName();if(!n.startsWith("net/minecraft/world/entity/")||!n.endsWith(".class"))continue;
    Class<?> c;try{c=Class.forName(n.substring(0,n.length()-6).replace('/','.'));}catch(Throwable t){System.err.println("skip "+n+" "+t);continue;}
    List<String> l=new ArrayList<>();for(Field f:c.getDeclaredFields())if(Modifier.isStatic(f.getModifiers())&&f.getType()==acc){f.setAccessible(true);Object o=f.get(null);gid.setAccessible(true);gser.setAccessible(true);l.add(gid.invoke(o)+" "+c.getSimpleName()+"."+f.getName()+" "+names.get(gser.invoke(o)));}
    own.put(c,l);}}
  Class<?> et=Class.forName("net.minecraft.world.entity.EntityType");
  Class<?> holder;try{holder=Class.forName("net.minecraft.world.entity.EntityTypes");}catch(ClassNotFoundException e){holder=et;}
  Class<?> br;try{br=Class.forName("net.minecraft.core.registries.BuiltInRegistries");}catch(ClassNotFoundException e){br=null;}
  Object reg=br.getField("ENTITY_TYPE").get(null);Method key=null;for(Method m:reg.getClass().getMethods())if(m.getName().equals("getKey")&&m.getParameterCount()==1){key=m;}
  key.setAccessible(true);
  for(Field f:holder.getDeclaredFields())if(f.getType()==et&&Modifier.isStatic(f.getModifiers())){
    Type g=((ParameterizedType)f.getGenericType()).getActualTypeArguments()[0];Class<?> c=(Class<?>)(g instanceof ParameterizedType p?p.getRawType():g);
    f.setAccessible(true);TreeMap<Integer,String> all=new TreeMap<>();for(Class<?> x=c;x!=null;x=x.getSuperclass())for(String s:own.getOrDefault(x,List.of()))all.put(Integer.parseInt(s.split(" ")[0]),s);
    out.println("E "+key.invoke(reg,f.get(null))+" "+c.getSimpleName());for(String s:all.values())out.println("D "+s);}
  out.close();System.exit(0);
 }}
