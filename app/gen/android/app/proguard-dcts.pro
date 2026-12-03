-keep class com.dcts.client.InboxService {
    public static void notifyMessage(android.content.Context, java.lang.String, java.lang.String);
}
-keep class com.dcts.client.InboxService$Companion { *; }
-keep class com.dcts.client.Updater {
    public static void installApk(android.content.Context, java.lang.String);
}
