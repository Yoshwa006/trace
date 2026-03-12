# Watch Tomcat
trace --file /var/log/tomcat9/catalina.out

# Run your Spring Boot app and watch logs directly
java -jar myapp.jar | trace

# Maven
mvn spring-boot:run | trace