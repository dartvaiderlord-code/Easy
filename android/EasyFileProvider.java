package org.easy.lan;
import android.content.*;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;
import java.io.*;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;

/** Read-only, URI-granted access to individually selected private images. */
public final class EasyFileProvider extends ContentProvider {
    private static final ConcurrentHashMap<String,Item> ITEMS=new ConcurrentHashMap<>();
    private static final class Item {
        final File file;final String name,mime;
        Item(File f,String n,String m){file=f;name=n;mime=m;}
    }
    static Uri share(Context context,File file,String name)throws IOException{
        File canonical=file.getCanonicalFile();
        boolean allowed=false;
        for(String folder:new String[]{"received","imports","voice"}){
            File root=new File(context.getFilesDir(),folder).getCanonicalFile();
            if(canonical.getPath().startsWith(root.getPath()+File.separator)){allowed=true;break;}
        }
        if(!allowed||!canonical.isFile())throw new FileNotFoundException("Private attachment missing");
        String ext=name.substring(name.lastIndexOf('.')+1).toLowerCase(java.util.Locale.ROOT);
        String mime=MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
        if(mime==null||!mime.startsWith("image/"))throw new IOException("Unsupported image");
        String id=UUID.randomUUID().toString();
        ITEMS.put(id,new Item(canonical,name,mime));
        if(ITEMS.size()>128){
            for(String old:ITEMS.keySet())if(!old.equals(id)){ITEMS.remove(old);break;}
        }
        return new Uri.Builder().scheme("content").authority(context.getPackageName()+".attachments").appendPath(id).appendPath(name).build();
    }
    private Item item(Uri uri){
        java.util.List<String> p=uri.getPathSegments();
        Item item=p.size()==2?ITEMS.get(p.get(0)):null;
        if(item==null)throw new IllegalArgumentException("Unknown attachment");
        return item;
    }
    @Override public boolean onCreate(){return true;}
    @Override public String getType(Uri uri){return item(uri).mime;}
    @Override public Cursor query(Uri uri,String[] projection,String selection,String[] args,String sort){
        Item i=item(uri);
        String[] columns=projection==null?new String[]{OpenableColumns.DISPLAY_NAME,OpenableColumns.SIZE}:projection;
        MatrixCursor c=new MatrixCursor(columns);
        Object[] values=new Object[columns.length];
        for(int k=0;k<columns.length;k++){
            if(OpenableColumns.DISPLAY_NAME.equals(columns[k]))values[k]=i.name;
            else if(OpenableColumns.SIZE.equals(columns[k]))values[k]=i.file.length();
        }
        c.addRow(values);return c;
    }
    @Override public ParcelFileDescriptor openFile(Uri uri,String mode)throws FileNotFoundException{
        if(!"r".equals(mode))throw new FileNotFoundException("Read only");
        return ParcelFileDescriptor.open(item(uri).file,ParcelFileDescriptor.MODE_READ_ONLY);
    }
    @Override public Uri insert(Uri u,ContentValues v){throw new UnsupportedOperationException();}
    @Override public int update(Uri u,ContentValues v,String s,String[] a){throw new UnsupportedOperationException();}
    @Override public int delete(Uri u,String s,String[] a){throw new UnsupportedOperationException();}
}
