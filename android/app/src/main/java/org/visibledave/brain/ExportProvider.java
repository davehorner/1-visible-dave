package org.visibledave.brain;

import android.app.Activity;
import android.content.*;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.*;

/** Read-only access to one exported file, granted only to the chosen recipient. */
public final class ExportProvider extends ContentProvider {
    private File resolve(Uri uri) throws FileNotFoundException {
        String name=uri.getLastPathSegment();
        if(name==null || name.contains("/") || name.contains("\\")) throw new FileNotFoundException("Invalid export");
        try {
            File[] roots={getContext().getExternalFilesDir(null),getContext().getFilesDir()};
            for(File root:roots) if(root!=null) {
                File file=new File(root,name).getCanonicalFile();
                if(file.getParentFile().equals(root.getCanonicalFile()) && file.isFile()) return file;
            }
        } catch(IOException e) {throw new FileNotFoundException(e.getMessage());}
        throw new FileNotFoundException("Export not found");
    }
    @Override public boolean onCreate(){return true;}
    private static String mimeType(String path){String name=path.toLowerCase();return name.endsWith(".webp")?"image/webp":name.endsWith(".nii.gz")?"application/gzip":"model/stl";}
    @Override public String getType(Uri uri){return mimeType(uri.toString());}
    @Override public ParcelFileDescriptor openFile(Uri uri,String mode) throws FileNotFoundException {
        if(!"r".equals(mode)) throw new FileNotFoundException("Read only");
        return ParcelFileDescriptor.open(resolve(uri),ParcelFileDescriptor.MODE_READ_ONLY);
    }
    @Override public Cursor query(Uri uri,String[] projection,String selection,String[] args,String order){
        try {
            File file=resolve(uri);String[] cols=projection!=null?projection:new String[]{OpenableColumns.DISPLAY_NAME,OpenableColumns.SIZE};
            MatrixCursor cursor=new MatrixCursor(cols);Object[] row=new Object[cols.length];
            for(int i=0;i<cols.length;i++) row[i]=OpenableColumns.DISPLAY_NAME.equals(cols[i])?file.getName():OpenableColumns.SIZE.equals(cols[i])?file.length():null;
            cursor.addRow(row);return cursor;
        }catch(FileNotFoundException e){return null;}
    }
    @Override public Uri insert(Uri uri,ContentValues values){throw new UnsupportedOperationException();}
    @Override public int update(Uri uri,ContentValues values,String s,String[] args){throw new UnsupportedOperationException();}
    @Override public int delete(Uri uri,String s,String[] args){throw new UnsupportedOperationException();}
    public static boolean openExport(Activity activity,String path,boolean share){
        Uri uri=new Uri.Builder().scheme("content").authority("org.visibledave.brain.exports").appendPath(new File(path).getName()).build();
        String mime=mimeType(path);
        Intent intent=new Intent(share?Intent.ACTION_SEND:Intent.ACTION_VIEW);
        if(share){intent.setType(mime);intent.putExtra(Intent.EXTRA_STREAM,uri);} else intent.setDataAndType(uri,mime);
        intent.setClipData(ClipData.newRawUri("Visible Dave export",uri));intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try {activity.startActivity(Intent.createChooser(intent,share?"Share export":"Open export"));return true;}
        catch(ActivityNotFoundException e){return false;}
    }
}
